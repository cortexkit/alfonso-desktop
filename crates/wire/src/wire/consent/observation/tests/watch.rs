use super::*;
use crate::wire::consent::{Item, ListPageMode, WatchEvent, item, page, read_row};
use serde_json::value::RawValue;

fn listing(rows: &[&str]) -> String {
    format!(r#"{{"records":[{}]}}"#, rows.join(","))
}

fn watch_list(approvals: &mut Approvals, rows: &[&str]) {
    let mut list = ListEvidence::default();
    list.fold_page(listing(rows).as_bytes(), ListPageMode::Display, |_| {})
        .unwrap();
    approvals.apply_watch_event(Some(A), Some(A), WatchEvent::All(list));
}

#[test]
fn skipped_watch_and_list_rows_use_the_same_checked_identity_and_keep_the_diagnostic() {
    let skipped = r#"{"elicitationId":"tracked","state":"answered"}"#;
    let raw: &RawValue = serde_json::from_str(skipped).unwrap();
    let (card, row) = read_row(raw, false);
    assert_eq!(card.unwrap_err(), "card tracked: no options");
    assert_eq!(row.unwrap().id, "tracked");
    let (cards, _, diagnostics) = page(listing(&[skipped]).as_bytes()).unwrap();
    assert!(cards.is_empty());
    assert_eq!(diagnostics, ["card tracked: no options"]);
    let event = format!(r#"{{"type":"changed","card":{skipped},"cursor":2}}"#);
    assert_eq!(
        item(event.as_bytes()).unwrap(),
        Item::Skipped {
            cursor: 2.into(),
            id: Some("tracked".into())
        }
    );
}

#[test]
fn any_raw_change_including_inside_the_carrier_prevents_exact_match() {
    use crate::wire::consent::observation::corroboration::same_pending_grant;
    let a = r#"{"elicitationId":"x","kind":"grant","state":"pending","grant":{}}"#;
    let a_card = card_from_bytes(a.as_bytes()).unwrap();
    assert!(same_pending_grant(&a_card, &a_card));
    for changed in [a.replace(":\"x\"", ": \"x\""), a.replace(":{}", ":{ }")] {
        let b = card_from_bytes(changed.as_bytes()).unwrap();
        assert!(b.has_positive_grant_identity());
        assert_eq!(
            (&a_card.id, &a_card.state, a_card.round),
            (&b.id, &b.state, b.round)
        );
        assert_ne!(
            a_card.grant_frame_fingerprint(),
            b.grant_frame_fingerprint()
        );
        assert!(!same_pending_grant(&a_card, &b));
    }
    let mut unequal = a_card.clone();
    unequal.title = "a different title".into();
    assert_eq!(
        a_card.grant_frame_fingerprint(),
        unequal.grant_frame_fingerprint()
    );
    assert!(!same_pending_grant(&a_card, &unequal));
}

#[test]
fn auxiliary_only_routes_do_not_keep_veto_entries_for_ordinary_ids() {
    let (mut approvals, routes, rules) = (Approvals::default(), Routes::new(), rules());
    let route = routes.paired(A).unwrap();
    let conn = route.conn().unwrap();
    let x = r#"{"elicitationId":"x","kind":"grant","state":"pending","grant":{}}"#;
    watch_list(&mut approvals, &[x]);
    let _auxiliary = approvals
        .begin_grant_list(&route, conn, &routes, &rules)
        .unwrap();
    let before = approvals
        .grant_observations
        .route(Some(A))
        .unwrap()
        .entries
        .len();
    for n in 0..50 {
        let add = format!(
            r#"{{"type":"changed","card":{{"elicitationId":"ordinary-{n}","state":"pending","options":[]}}}}"#
        );
        let remove = format!(r#"{{"type":"removed","elicitation_id":"ordinary-{n}"}}"#);
        let skipped = format!(r#"{{"elicitationId":"skipped-{n}","state":"answered"}}"#);
        let conflict =
            format!(r#"{{"elicitationId":"conflict-{n}","state":"pending","options":[]}}"#);
        let different = conflict.replace("options", r#"title":"different","options"#);
        for event in [
            add,
            remove,
            format!(r#"{{"type":"changed","card":{skipped}}}"#),
        ] {
            let event = item(event.as_bytes()).unwrap().advance(&mut None).unwrap();
            approvals.apply_watch_event(Some(A), None, event);
        }
        watch_list(&mut approvals, &[x, &skipped, &conflict, &different]);
    }
    assert_eq!(
        approvals
            .grant_observations
            .route(Some(A))
            .unwrap()
            .entries
            .len(),
        before
    );
    let marker = approvals.grant_visit_marker(Some(A), "x");
    watch_list(
        &mut approvals,
        &[x, r#"{"elicitationId":"x","state":"answered"}"#],
    );
    assert!(marker != approvals.grant_visit_marker(Some(A), "x"));
    assert!(approvals.cards["x"].is_grant());
}

#[test]
fn a_completed_typed_list_keeps_removal_vetoes_and_refresh_cannot_touch_a_held_grant() {
    let (mut approvals, routes, rules) = (Approvals::default(), Routes::new(), rules());
    let x = grant("x", 100);
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![x.clone(), ordinary("ordinary")])
    ));
    let opening = entry(&approvals, Some(A), "x").opening;
    let marker = approvals.grant_visit_marker(Some(A), "x");
    let observation = approvals.observation;
    assert!(!approvals.refresh(Some(A), Box::new(grant("x", 99))));
    assert_eq!(approvals.cards["x"], x);
    assert_eq!(entry(&approvals, Some(A), "x").opening, opening);
    assert!(entry(&approvals, Some(A), "x").observation.is_some());
    assert!(marker == approvals.grant_visit_marker(Some(A), "x"));
    assert_eq!(approvals.observation, observation);

    let removal = br#"{"type":"removed","elicitation_id":"ordinary"}"#;
    let event = item(removal).unwrap().advance(&mut None).unwrap();
    assert!(approvals.apply_watch_event(Some(A), None, event));
    let veto = entry(&approvals, Some(A), "ordinary");
    assert!(veto.event > 0 && veto.observation.is_none() && !veto.was_grant);
    assert!(!approvals.cards.contains_key("ordinary"));
}
