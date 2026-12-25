use serde::Deserialize;
use serde_json::value::RawValue;

use super::*;

struct Case {
    approvals: Approvals,
    routes: Routes,
    rules: Rules,
    at: Option<&'static str>,
}

impl Case {
    fn new(at: Option<&'static str>) -> Self {
        Self {
            approvals: Approvals::default(),
            routes: Routes::new(),
            rules: rules(),
            at,
        }
    }

    fn route(&self) -> LiveRoute {
        match self.at {
            None => self.routes.here().unwrap(),
            Some(at) => self.routes.paired(at).unwrap(),
        }
    }

    fn begin(&mut self, kind: ReadKind) -> ReadStart {
        let route = self.route();
        match route.conn() {
            Some(conn) => self
                .approvals
                .begin_read(&route, conn, kind, &self.routes, &self.rules)
                .unwrap(),
            None => self.approvals.begin_on(
                ReadRoute::selected(&route, &self.routes, &self.rules).unwrap(),
                kind,
            ),
        }
    }

    fn finish(&mut self, start: ReadStart, reply: ObservedRead) -> Option<bool> {
        let route = self.route();
        match route.conn() {
            Some(conn) => {
                self.approvals
                    .apply_observed(&route, conn, start, reply, &self.routes, &self.rules)
            }
            None => self.approvals.apply_on_observed(
                ReadRoute::selected(&route, &self.routes, &self.rules).unwrap(),
                start,
                reply,
            ),
        }
    }

    fn finish_list(&mut self, start: ReadStart, body: &str) -> Option<bool> {
        let reply = start.parse_list(&[body.as_bytes()]).unwrap();
        self.finish(start, reply)
    }

    fn finish_get(&mut self, start: ReadStart, body: &str) -> Option<bool> {
        let reply = start.parse_get(Some(body.as_bytes())).unwrap();
        self.finish(start, reply)
    }

    fn list(&mut self, rows: &[&str]) {
        let start = self.begin(ReadKind::List);
        assert!(self.finish_list(start, &page(rows, false)).is_some());
    }

    fn get(&mut self, id: &str, row: &str) {
        let start = self.begin(ReadKind::Get(id.into()));
        assert!(self.finish_get(start, &reply(row)).is_some());
    }

    fn opening(&self, id: &str) -> Option<u64> {
        self.approvals
            .observed_grant(&self.route(), id, &self.routes, &self.rules)
            .map(|(_, n)| n)
    }

    fn flags(&self) -> (bool, bool) {
        let flags = self.approvals.list_flags(self.at);
        (flags.read, flags.failed)
    }

    fn card(&self, id: &str) -> Option<&Card> {
        self.approvals.cards.get(id)
    }
}

fn row(id: &str, deadline: u64) -> String {
    format!(
        r#"{{"elicitationId":"{id}","kind":"grant","state":"pending","expiresAtMs":{deadline},"grant":{{}}}}"#
    )
}

fn ordinary_row(id: &str) -> String {
    format!(r#"{{"elicitationId":"{id}","kind":"consent","state":"pending","options":[]}}"#)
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

fn reply(row: &str) -> String {
    format!(r#"{{"result":{row}}}"#)
}

#[test]
fn only_reads_started_after_loss_on_the_same_owner_qualify() {
    let mut case = Case::new(Some(A));
    let clock: GrantClock = case.approvals.grant_clock();
    let first = case.begin(ReadKind::Get("x".into()));
    let lost: ReadStamp = std::thread::spawn(move || clock.stamp()).join().unwrap();
    let second = case.begin(ReadKind::Get("x".into()));
    assert!(!first.began_after(&lost));
    assert!(second.began_after(&lost));
    let other = Approvals::default().grant_clock().stamp();
    assert!(!second.began_after(&other));
    let newer = case.approvals.grant_clock().stamp();
    assert!(!second.began_after(&newer));
}

#[test]
fn the_display_change_flag_is_not_evidence_of_a_status_match() {
    let mut case = Case::new(Some(A));
    let x = row("x", 100);
    case.list(&[&x]);
    let get = case.begin(ReadKind::Get("x".into()));
    let parsed = get.parse_get(Some(reply(&x).as_bytes())).unwrap();
    assert_eq!(parsed.grant_get().unwrap().id, "x");
    assert_eq!(case.finish(get, parsed), Some(false));

    let get = case.begin(ReadKind::Get("x".into()));
    let parsed = get
        .parse_get(Some(reply(&row("y", 100)).as_bytes()))
        .unwrap();
    assert!(parsed.grant_get().is_none());
    assert_eq!(case.finish(get, parsed), Some(false));
    assert!(case.opening("x").is_none());

    let get = case.begin(ReadKind::Get("x".into()));
    let parsed = get.parse_get(Some(reply(&x).as_bytes())).unwrap();
    assert!(parsed.grant_get().is_some());
    case.list(&[]);
    assert_eq!(case.finish(get, parsed), None);
    assert!(case.card("x").is_none());
}

#[test]
fn a_pending_get_with_answer_fields_outside_the_record_is_not_status_evidence() {
    let mut case = Case::new(Some(A));
    let x = row("x", 100);
    for member in [
        "answeredAtMs",
        "answeredChoiceId",
        "answeredDevice",
        "answeredSurface",
        "alreadyAnswered",
    ] {
        let body = format!(r#"{{"result":{x},"{member}":true}}"#);
        let get = case.begin(ReadKind::Get("x".into()));
        let parsed = get.parse_get(Some(body.as_bytes())).unwrap();
        assert!(
            parsed.grant_get().is_none(),
            "accepted {member} next to result"
        );
        assert_eq!(case.finish(get, parsed), Some(false));
        assert!(case.card("x").is_none());
    }
}

#[test]
fn reply_fields_inside_a_pending_record_cannot_release_an_answer() {
    let mut case = Case::new(Some(A));
    let x = row("x", 100);
    for member in [
        "code",
        "ok",
        "alreadyAnswered",
        "error",
        "elicitation",
        "result",
    ] {
        let nested = x.replacen('{', &format!(r#"{{"{member}":true,"#), 1);
        case.list(&[&x]);
        assert!(case.opening("x").is_some());
        let get = case.begin(ReadKind::Get("x".into()));
        let parsed = get.parse_get(Some(reply(&nested).as_bytes())).unwrap();
        assert!(parsed.grant_get().is_none(), "accepted nested {member}");
        assert_eq!(case.finish(get, parsed), Some(false));
        assert!(case.opening("x").is_none());
        case.list(&[&nested]);
        assert!(case.opening("x").is_none(), "list accepted nested {member}");
    }
}

#[test]
fn a_longer_deadline_survives_replacement_and_removal_between_polls() {
    let examples = bot_cases();
    let mut value: serde_json::Value =
        serde_json::from_str(examples[0].paired_desktop_get.reply.get()).unwrap();
    let id = value["result"]["elicitationId"]
        .as_str()
        .unwrap()
        .to_owned();
    let maximum = value["result"]["expiresAtMs"].as_i64().unwrap();
    let mut at = |deadline| {
        value["result"]["expiresAtMs"] = serde_json::Value::from(deadline);
        value["result"].to_string()
    };
    let short = at(maximum - 1000);
    let long = at(maximum);
    for route in [None, Some(A)] {
        let mut case = Case::new(route);
        let computer = route.unwrap_or(HERE);
        case.list(&[&short]);
        assert_eq!(
            case.approvals.grant_deadline_ms(computer, &id),
            Some(maximum - 1000)
        );
        let stale = case.begin(ReadKind::Get(id.clone()));
        case.list(&[&short]);
        assert_eq!(case.finish_get(stale, &reply(&long)), None);
        assert_eq!(
            case.approvals.grant_deadline_ms(computer, &id),
            Some(maximum - 1000)
        );
        case.list(&[&long]);
        case.get(&id, &short);
        case.list(&[]);
        assert!(case.card(&id).is_none());
        case.approvals.prune_grant_deadlines(maximum - 1);
        assert_eq!(
            case.approvals.grant_deadline_ms(computer, &id),
            Some(maximum)
        );
        assert_eq!(case.approvals.grant_deadline_ms(B, &id), None);
        case.approvals.prune_grant_deadlines(maximum);
        assert_eq!(case.approvals.grant_deadline_ms(computer, &id), None);
    }
}

#[test]
fn gets_respect_newer_items_and_full_list_omissions() {
    for route in [None, Some(A)] {
        let mut case = Case::new(route);
        let (x, y, shorter) = (row("x", 100), row("y", 100), row("x", 90));
        case.list(&[&x, &y]);
        let y_opening = case.opening("y").unwrap();
        let stale = case.begin(ReadKind::Get("x".into()));
        let newer = case.begin(ReadKind::Get("x".into()));
        assert!(newer.number > stale.number);
        assert_eq!(case.finish_get(newer, &reply(&shorter)), Some(true));
        let newer_opening = case.opening("x").unwrap();
        assert_eq!(case.finish_get(stale, &reply(&x)), None);
        assert_eq!(case.card("x"), Some(&grant("x", 90)));
        assert_eq!(case.opening("x"), Some(newer_opening));
        assert_eq!(case.opening("y"), Some(y_opening));

        let never_seen = case.begin(ReadKind::Get("absent".into()));
        case.list(&[&y]);
        assert_eq!(
            case.finish_get(never_seen, &reply(&row("absent", 100))),
            None
        );
        assert!(case.card("absent").is_none());
        assert_eq!(case.flags(), (true, false));
    }
}

#[test]
fn older_list_applies_each_item_without_reobserving_newer_cards_or_reviving_removals() {
    for route in [None, Some(A)] {
        let (x, y, z) = (row("x", 100), row("y", 100), row("z", 100));
        let shorter_x = row("x", 90);
        let older_z = ordinary_row("z");
        let older_y = ordinary_row("y");
        let ordinary = ordinary_row("unrelated");
        for rows in [
            vec![shorter_x.as_str()],
            vec![x.as_str(), &shorter_x],
            vec![],
        ] {
            let mut case = Case::new(route);
            case.list(&[&x, &y, &z]);
            let x_old = case.opening("x").unwrap();
            let list = case.begin(ReadKind::List);
            let y_shorter = row("y", 90);
            case.get("y", &y_shorter);
            let y_opening = case.opening("y").unwrap();
            let y_event = entry(&case.approvals, route, "y").event;
            assert!(
                case.approvals
                    .apply_watch_event(route, None, WatchEvent::Removed("z".into()))
            );
            let z_event = entry(&case.approvals, route, "z").event;

            let mut all = rows.clone();
            all.extend([older_y.as_str(), &older_z, &ordinary]);
            assert_eq!(case.finish_list(list, &page(&all, false)), Some(true));
            assert_eq!(case.card("y"), Some(&grant("y", 90)));
            assert_eq!(case.opening("y"), Some(y_opening));
            assert_eq!(entry(&case.approvals, route, "y").event, y_event);
            assert!(case.card("z").is_none());
            assert_eq!(entry(&case.approvals, route, "z").event, z_event);
            assert!(!case.card("unrelated").unwrap().is_grant());
            assert_eq!(case.flags(), (true, false));
            match rows.len() {
                0 => assert!(case.card("x").is_none()),
                1 => {
                    assert_eq!(case.card("x"), Some(&grant("x", 90)));
                    assert!(case.opening("x").unwrap() > x_old);
                }
                _ => {
                    // For a repeated id, the display keeps the first row from
                    // a paired computer's list but the last row from this
                    // computer's list. Neither row is authoritative.
                    let displayed = grant("x", if route.is_some() { 100 } else { 90 });
                    assert_eq!(case.card("x"), Some(&displayed));
                    assert!(case.opening("x").is_none());
                }
            }
        }
    }
}

#[test]
fn superseded_list_updates_ordinary_cards_without_grant_vetoes_or_omission_changes() {
    for route in [None, Some(A)] {
        for extra in [vec![], vec!["null"]] {
            let mut case = Case::new(route);
            let (x, y, x_other, z) = (row("x", 100), row("y", 100), row("x", 90), row("z", 100));
            case.list(&[&x, &y]);
            let stale = case.begin(ReadKind::List);
            case.list(&[&x]);
            let opening = case.opening("x").unwrap();
            let barrier = case
                .approvals
                .grant_observations
                .route(route)
                .unwrap()
                .full_list;
            let ordinary = ordinary_row("ordinary");
            let mut stale_rows = vec![x.as_str(), &x_other, &y, &z, &ordinary];
            stale_rows.extend(extra);
            assert_eq!(
                case.finish_list(stale, &page(&stale_rows, false)),
                Some(true)
            );
            assert_eq!(
                case.approvals
                    .grant_observations
                    .route(route)
                    .unwrap()
                    .full_list,
                barrier
            );
            assert_eq!(case.opening("x"), Some(opening));
            assert_eq!(case.card("x"), Some(&grant("x", 100)));
            assert!(case.card("y").is_none() && case.card("z").is_none());
            assert!(case.card("ordinary").is_some());
            assert_eq!(case.flags(), (true, false));
        }
    }
}

#[test]
fn list_conflicts_are_detected_across_pages_before_filtering_and_identical_rows_recover() {
    let (x, y, changed) = (row("x", 100), row("y", 100), row("x", 90));
    let skipped = r#"{"elicitationId":"x","kind":"consent","state":"answered"}"#;
    let answered = x.replace("pending", "answered");
    for route in [None, Some(A)] {
        for conflict in [&changed, skipped, &answered] {
            for reverse in [false, true] {
                let mut case = Case::new(route);
                case.list(&[&x, &y]);
                let y_opening = case.opening("y").unwrap();
                let (first, last) = if reverse {
                    (conflict, x.as_str())
                } else {
                    (x.as_str(), conflict)
                };
                let start = case.begin(ReadKind::List);
                let part = page(&[first, &y], true);
                let end = page(&[last], false);
                assert!(start.parse_list(&[part.as_bytes()]).is_err());
                let parsed = start
                    .parse_list(&[part.as_bytes(), end.as_bytes()])
                    .unwrap();
                assert!(case.finish(start, parsed).is_some());
                assert!(case.opening("x").is_none());
                assert_eq!(case.opening("y"), Some(y_opening));
                assert!(case.card("x").is_some());

                let start = case.begin(ReadKind::List);
                let part = page(&[&x], true);
                let end = page(&[&x, &y], false);
                let parsed = start
                    .parse_list(&[part.as_bytes(), end.as_bytes()])
                    .unwrap();
                assert!(case.finish(start, parsed).is_some());
                let recovered = case.opening("x").unwrap();
                case.list(&[&x]);
                assert_eq!(case.opening("x"), Some(recovered));
            }
        }
    }
}

#[test]
fn unreadable_list_row_invalidates_the_route_at_list_start_without_poisoning_newer_gets() {
    let (x, y, y_shorter) = (row("x", 100), row("y", 100), row("y", 90));
    let wrapped = reply(&x);
    let bad_state = x.replace("pending", "unknown");
    let bad_round = x.replacen('{', r#"{"round":-1,"#, 1);
    let duplicate_id = x.replacen('{', r#"{"elicitationId":"unknown","#, 1);
    for route in [None, Some(A)] {
        for skip in ["null", &wrapped, &bad_state, &bad_round, &duplicate_id] {
            let mut case = Case::new(route);
            case.list(&[&x, &y]);
            let stale_unseen = case.begin(ReadKind::Get("unseen".into()));
            let list = case.begin(ReadKind::List);
            case.get("y", &y_shorter);
            let y_opening = case.opening("y").unwrap();
            assert!(
                case.finish_list(list, &page(&[&x, &y, skip], false))
                    .is_some()
            );
            assert!(case.opening("x").is_none());
            assert_eq!(case.opening("y"), Some(y_opening));
            assert_eq!(case.card("y"), Some(&grant("y", 90)));
            assert_eq!(
                case.finish_get(stale_unseen, &reply(&row("unseen", 100))),
                None
            );
            case.get("x", &x);
            assert!(case.opening("x").is_some());
            assert_eq!(case.flags(), (true, false));
        }
    }
}

#[test]
fn malformed_get_invalidates_only_requested_id_without_touching_list_freshness() {
    let (x, y) = (row("x", 100), row("y", 100));
    let duplicate_id = x.replacen('{', r#"{"elicitationId":"y","#, 1);
    let with_answer = x.replacen('{', r#"{"answeredSurface":"operator_app","#, 1);
    let invalid = [
        format!(r#"{{"result":{x},"result":{y}}}"#),
        format!(r#"{{"result":{y},"result":{x}}}"#),
        reply(&duplicate_id),
        reply(&y),
        reply(&reply(&x)),
        reply("null"),
        reply(&with_answer),
        format!(r#"{{"result":{x},"error":{{}}}}"#),
        "not JSON".into(),
    ];
    for route in [None, Some(A)] {
        let mut case = Case::new(route);
        case.list(&[&x, &y]);
        let y_opening = case.opening("y").unwrap();
        for body in &invalid {
            let old = case.opening("x").unwrap();
            let get_x = case.begin(ReadKind::Get("x".into()));
            let get_y = case.begin(ReadKind::Get("y".into()));
            let y_event = entry(&case.approvals, route, "y").event;
            assert_eq!(case.finish_get(get_x, body), Some(false));
            assert!(case.opening("x").is_none());
            assert_eq!(case.card("x"), Some(&grant("x", 100)));
            assert_eq!(entry(&case.approvals, route, "y").event, y_event);
            assert_eq!(case.finish_get(get_y, &reply(&y)), Some(false));
            assert_eq!(case.opening("y"), Some(y_opening));
            assert_eq!(case.flags(), (true, false));
            case.get("x", &x);
            assert!(case.opening("x").unwrap() > old);
        }
    }
}

#[test]
fn wrapper_and_typed_list_failures_require_one_new_full_list_not_a_get() {
    let x = row("x", 100);
    for route in [None, Some(A)] {
        for typed in [false, true] {
            let mut case = Case::new(route);
            case.list(&[&x]);
            let before = case.opening("x").unwrap();
            let stale = case.begin(ReadKind::List);
            if typed {
                let fail = case.begin(ReadKind::List);
                let parsed = fail.list_failed("offline".into()).unwrap();
                assert_eq!(case.finish(fail, parsed), Some(true));
            } else {
                let failed = Update::Failed("offline".into());
                match route {
                    None => assert!(case.approvals.apply(failed)),
                    Some(at) => assert!(case.approvals.apply_there(at, failed)),
                }
            }
            assert_eq!(case.flags(), (true, true));
            case.get("x", &x);
            assert_eq!(case.flags(), (true, true));
            assert!(case.opening("x").is_none());
            let ordinary = ordinary_row("ordinary");
            assert_eq!(
                case.finish_list(stale, &page(&[&ordinary], false)),
                Some(true)
            );
            assert_eq!(case.flags(), (true, false));
            assert!(case.card("ordinary").is_some());
            assert!(
                case.opening("x").is_none(),
                "a list issued before the failure must not restore freshness"
            );
            case.list(&[&x]);
            assert!(case.opening("x").unwrap() > before);

            // Applying Update::Failed already recorded a list failure. The
            // unchanged failed flag must not count as a second failure.
            assert!(
                case.approvals
                    .apply_on(route, Update::Failed("offline".into()))
            );
            case.list(&[&x]);
            assert!(case.opening("x").is_some());
        }
    }
}

#[test]
fn superseded_list_cannot_overwrite_a_direct_public_failure() {
    let x = row("x", 100);
    for route in [None, Some(A)] {
        for clear_read in [false, true] {
            let mut case = Case::new(route);
            let stale = case.begin(ReadKind::List);
            case.list(&[&x]);
            let before = case.opening("x").unwrap();
            let (read, failed) = case.approvals.status_mut(route);
            if clear_read {
                *read = false;
            } else {
                *failed = Some("offline".into());
            }
            assert!(case.opening("x").is_none());
            assert_eq!(case.finish_list(stale, &page(&[&x], false)), Some(true));
            assert_eq!(case.flags(), (true, false));
            case.get("x", &x);
            assert!(
                case.opening("x").is_none(),
                "clearing the public flag must not erase the failure stamp"
            );
            case.list(&[&x]);
            assert!(case.opening("x").unwrap() > before);

            let (read, failed) = case.approvals.status_mut(route);
            if clear_read {
                *read = false;
            } else {
                *failed = Some("offline again".into());
            }
            case.list(&[&x]);
            assert!(
                case.opening("x").is_some(),
                "a failure already stamped at issue must not be stamped again"
            );
        }
    }
}

#[test]
fn route_wide_watch_invalidation_preserves_list_freshness_and_blocks_older_gets() {
    let (x, y) = (row("x", 100), row("y", 100));
    for route in [None, Some(A)] {
        let mut case = Case::new(route);
        case.list(&[&x, &y]);
        let x_opening = case.opening("x").unwrap();
        let stale = case.begin(ReadKind::Get("x".into()));
        let unknown = case.begin(ReadKind::Get("unknown".into()));
        case.approvals.invalidate_watch_item(route, None);
        assert_eq!(case.finish_get(stale, &reply(&x)), None);
        assert_eq!(case.finish_get(unknown, &reply(&row("unknown", 100))), None);
        assert!(case.opening("x").is_none() && case.opening("y").is_none());
        case.get("x", &x);
        assert!(case.opening("x").unwrap() > x_opening);
        assert!(case.opening("y").is_none());
    }
}

#[test]
fn a_new_pairing_link_or_epoch_requires_a_new_list_even_after_a_good_get() {
    let x = row("x", 100);
    for change in ["pairing", "link", "epoch", "consumer"] {
        let mut case = Case::new(match change {
            "pairing" | "link" => Some(A),
            _ => None,
        });
        case.list(&[&x]);
        let before = case.opening("x").unwrap();
        let inflight = case.begin(ReadKind::List);
        match change {
            "pairing" => case.rules.pair(pairing(A, 2)),
            "link" => {
                case.routes.paired.insert(A, conn(A));
            }
            "epoch" => case.routes.local.store(GENERATION + 1, Ordering::Relaxed),
            _ => case.routes.local = Arc::new(GENERATION.into()),
        }
        assert!(case.opening("x").is_none());
        assert_eq!(case.finish_list(inflight, &page(&[&x], false)), None);
        case.get("x", &x);
        assert!(case.opening("x").is_none());
        let after_get = entry(&case.approvals, case.at, "x").opening;
        case.list(&[&x]);
        assert_eq!(case.opening("x"), Some(after_get));
        assert!(after_get > before);

        if change == "pairing" {
            case.rules.pair(pairing(A, 1));
            assert!(case.opening("x").is_none());
            case.list(&[&x]);
            assert!(case.opening("x").unwrap() > after_get);
        }
    }
}

#[derive(Deserialize)]
struct Recording<'a> {
    #[serde(borrow)]
    reply: &'a RawValue,
}

#[derive(Deserialize)]
struct BotCase<'a> {
    #[serde(borrow)]
    paired_desktop_list: Recording<'a>,
    #[serde(borrow)]
    paired_desktop_get: Recording<'a>,
    #[serde(borrow)]
    old_reader: OldReader<'a>,
}

#[derive(Deserialize)]
struct OldReader<'a> {
    #[serde(borrow)]
    list: Recording<'a>,
}

#[derive(Deserialize)]
struct Fixture<'a> {
    #[serde(borrow)]
    cases: Vec<BotCase<'a>>,
}

fn bot_cases() -> Vec<BotCase<'static>> {
    serde_json::from_str::<Fixture<'_>>(fixture!("bot-grants-served-v1/cases.json"))
        .unwrap()
        .cases
}

#[test]
fn served_desktop_list_and_get_establish_observations_for_both_bot_grants() {
    let cases = bot_cases();
    assert_eq!(cases.len(), 2);
    for recording in cases {
        let mut case = Case::new(Some(A));
        let start = case.begin(ReadKind::List);
        assert_eq!(
            case.finish_list(start, recording.paired_desktop_list.reply.get()),
            Some(true)
        );
        assert_eq!(case.approvals.cards.len(), 1);
        let id = case.approvals.cards.keys().next().unwrap().clone();
        assert!(case.opening(&id).is_some());
        assert!(case.card(&id).unwrap().grant_review().is_some());
        case.approvals.invalidate_watch_item(Some(A), Some(&id));
        assert!(case.opening(&id).is_none());

        let start = case.begin(ReadKind::Get(id.clone()));
        assert!(
            case.finish_get(start, recording.paired_desktop_get.reply.get())
                .is_some()
        );
        assert!(case.opening(&id).is_some());
        assert!(case.card(&id).unwrap().grant_review().is_some());
    }
}

#[test]
fn readers_agree_on_the_unmodified_desktop_grant_rows_and_their_deadlines() {
    use crate::wire::consent::{RawFields, grant_frame::PendingGrant, page};
    use sha2::{Digest, Sha256};

    let recordings = bot_cases();
    assert_eq!(recordings.len(), 2);
    for (recording, now, deadline) in [
        (&recordings[0], 1_794_355_300_123, 1_794_441_700_123),
        (&recordings[1], 1_800_000_000_000, 1_800_000_600_000),
    ] {
        let body = recording.paired_desktop_list.reply.get().as_bytes();
        let (cards, more, skipped) = page(body).unwrap();
        let mut case = Case::new(Some(A));
        let start = case.begin(ReadKind::List);
        let ReadEvidence::List(checked) = start.parse_list(&[body]).unwrap().evidence else {
            panic!("a complete checked list");
        };
        assert!(more.is_none() && skipped.is_empty());
        assert_eq!(cards, checked.cards);
        let [card] = cards.as_slice() else {
            panic!("one card")
        };
        assert!(checked.authoritative(&card.id));
        let raw: &RawValue = serde_json::from_slice(body).unwrap();
        let page: RawFields<'_> = serde_json::from_str(raw.get()).unwrap();
        let result: RawFields<'_> = page.read("result").unwrap().unwrap();
        let rows: Vec<&RawValue> = result.read("records").unwrap().unwrap();
        let expected: [u8; 32] = Sha256::digest(rows[0].get().as_bytes()).into();
        assert_eq!(card.grant_frame_fingerprint(), Some(expected));
        assert_eq!(card.grant_deadline_ms(), Some(deadline));
        assert!(matches!(
            card.pending_grant(&card.id, now),
            Some(PendingGrant::Reviewed(_))
        ));
        assert!(card.pending_grant(&card.id, deadline).is_none());
    }
}

#[test]
fn conditional_list_cannot_restore_freshness_after_failure() {
    let recorded = fixture!("consent-phone-v1/list-unchanged.json");
    assert!(
        crate::wire::consent::page(recorded.as_bytes())
            .unwrap()
            .0
            .is_empty()
    );
    let (x, y) = (row("x", 100), row("y", 100));
    let conditional_with_rows = r#"{"result":{"records":[],"unchanged":true}}"#;
    for route in [None, Some(A)] {
        let mut case = Case::new(route);
        case.list(&[&x, &y]);
        assert!(
            case.approvals
                .apply_on(route, Update::Failed("offline".into()))
        );
        for body in [recorded, conditional_with_rows] {
            let start = case.begin(ReadKind::List);
            assert!(
                start.parse_list(&[body.as_bytes()]).is_err(),
                "a conditional reply is not a full list"
            );
            case.get("x", &x);
            case.get("y", &y);
            assert_eq!(case.flags(), (true, true));
            assert!(case.opening("x").is_none() && case.opening("y").is_none());
        }
        case.list(&[&x, &y]);
        assert!(case.opening("x").is_some() && case.opening("y").is_some());
    }
}

#[test]
fn a_get_or_malformed_page_cannot_supply_a_full_list() {
    let cases = bot_cases();
    let get_body = cases[0].paired_desktop_get.reply.get();
    let empty = cases[0].old_reader.list.reply.get();
    let malformed = [
        get_body,
        r#"{}"#,
        r#"{"result":{"revision":"only a revision"}}"#,
        r#"{"records":null}"#,
        r#"{"records":{}}"#,
        r#"{"records":[],"unchanged":"false"}"#,
        r#"{"records":[],"revision":17}"#,
        r#"{"records":[],"result":{"records":[]}}"#,
        r#"{"result":{"records":[],"kind":"grant","elicitationId":"x"}}"#,
        r#"{"result":{"records":[],"ok":false,"code":"conflict"}}"#,
        r#"{"result":{"records":[],"error":{}}}"#,
        r#"{"result":{"records":[],"records":[]}}"#,
    ];
    let (x, y) = (row("x", 100), row("y", 100));
    for route in [None, Some(A)] {
        let mut case = Case::new(route);
        case.list(&[&x, &y]);
        assert!(
            case.approvals
                .apply_on(route, Update::Failed("offline".into()))
        );
        for body in malformed {
            let start = case.begin(ReadKind::List);
            assert!(
                start.parse_list(&[body.as_bytes()]).is_err(),
                "only complete list pages count"
            );
        }
        case.get("x", &x);
        case.get("y", &y);
        assert!(case.opening("x").is_none() && case.opening("y").is_none());
        let start = case.begin(ReadKind::List);
        assert_eq!(case.finish_list(start, empty), Some(true));
        assert!(case.card("x").is_none() && case.card("y").is_none());
        assert_eq!(case.flags(), (true, false));
        case.get("x", &x);
        case.get("y", &y);
        assert!(case.opening("x").is_some() && case.opening("y").is_some());
    }
}

#[test]
fn contradictory_pending_grant_invalidates_only_its_id_in_lists_and_gets() {
    #[derive(Deserialize)]
    struct Get<'a> {
        #[serde(borrow)]
        result: &'a RawValue,
    }

    let cases = bot_cases();
    let get: Get<'_> = serde_json::from_str(cases[0].paired_desktop_get.reply.get()).unwrap();
    let x = get.result.get();
    let id = card_from_bytes(x.as_bytes()).unwrap().id;
    let y = row("unrelated", 100);
    for route in [None, Some(A)] {
        let mut case = Case::new(route);
        case.list(&[x, &y]);
        let unrelated = case.opening("unrelated").unwrap();
        for contradiction in [
            r#""answeredSurface":"operator_app""#,
            r#""answeredChoiceId":"approve""#,
            r#""answeredAtMs":0"#,
            r#""answeredDevice":null"#,
            r#""error":{"code":"conflict"}"#,
        ] {
            let old = case.opening(&id).unwrap();
            let bad = x.replacen('{', &format!("{{{contradiction},"), 1);
            case.get(&id, &bad);
            assert!(case.opening(&id).is_none());
            assert_eq!(case.opening("unrelated"), Some(unrelated));
            case.list(&[&bad, &y]);
            assert!(
                case.opening(&id).is_none(),
                "a list must reject the same contradictory pending grant as a get"
            );
            assert!(case.card(&id).unwrap().grant_review().is_some());
            assert_eq!(case.opening("unrelated"), Some(unrelated));
            case.get(&id, x);
            let recovered = case.opening(&id).unwrap();
            assert!(recovered > old);
            case.list(&[x, &y]);
            assert_eq!(case.opening(&id), Some(recovered));
            assert_eq!(case.opening("unrelated"), Some(unrelated));
        }
    }
}
