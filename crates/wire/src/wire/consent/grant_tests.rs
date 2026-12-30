use super::*;
use serde_json::json;

fn served() -> Value {
    serde_json::from_str(fixture!("grant-card-v2.3/cases.json")).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn checked_get(reply: &Value) -> Card {
    card_from_bytes(&bytes(reply)).unwrap()
}

fn unreviewable(card: &Card, id: &str, round: u64) {
    assert_eq!(
        (&*card.id, card.round, &*card.state),
        (id, round, "pending")
    );
    assert_eq!(card.kind, "grant");
    assert!(
        card.grant_review().is_none(),
        "malformed card kept a review"
    );
    assert!(!card.can_grant());
    assert!(card.options.is_empty());
    assert!(card.expires_at.is_none());
    assert!(card.requester.is_empty());
    assert!(card.vault.is_none() && card.sandbox_escape.is_none());
}

fn duplicate(raw: &str, needle: &str, replacement: &str) -> String {
    let bytes = raw.replacen(needle, replacement, 1);
    assert_ne!(raw, bytes);
    bytes
}

fn one_repository() -> Value {
    served()["cases"][2]["get"]["reply"]["result"].take()
}

/// A card with a temporary preview that comes to carry a permission marker
/// is answered only from its own review: neither an Allow kept on the
/// opened text nor a kept decline goes again for it, and no new answer can
/// be built on the text.
#[test]
fn a_marked_grant_never_takes_an_answer_made_on_a_temporary_preview() {
    let file: Value = serde_json::from_str(fixture!("transient-preview-v1/phone.json")).unwrap();
    let previewed = card(&file["get"]["reply"]).unwrap();
    assert!(previewed.transient_preview.is_some() && !previewed.is_grant());
    let mut hold = transient_preview::Hold::default();
    let ticket = hold.ask(&previewed).unwrap();
    let reply =
        transient_preview::opened(&previewed.id, &bytes(&file["preview_open"]["reply"])).unwrap();
    assert!(hold.receive(&ticket, Some(&previewed), reply));
    let open = hold.get(&previewed).unwrap();
    let answers = [("create_once", Some(open)), ("deny", None)];
    let mut kept = AnswerRequests::default();
    for (choice, opened) in answers {
        let answer = Arc::new(AnswerRequest::previewed(&previewed, choice, opened).unwrap());
        kept.keep(&previewed, answer).unwrap();
        assert!(kept.previewed(&previewed, choice, opened).is_some());
    }

    let mut marked = previewed.clone();
    marked.grant = checked_get(&one_repository()).grant;
    assert!(marked.is_grant() && marked.transient_preview.is_some());
    assert!(open.fits(&marked), "only the marker tells the cards apart");
    for (choice, opened) in answers {
        assert!(
            kept.previewed(&marked, choice, opened).is_none(),
            "{choice}: a grant inherited a previewed answer"
        );
        assert!(
            kept.get(&marked, choice).is_none(),
            "{choice}: a grant inherited a plain retry"
        );
        assert!(AnswerRequest::previewed(&marked, choice, opened).is_err());
    }
}

#[test]
fn the_local_grant_wins_in_both_arrival_orders_and_only_its_link_can_remove_it() {
    let local = checked_get(&one_repository());
    let mut paired = one_repository();
    paired["grant"] = Value::Null;
    let paired = checked_get(&paired);
    assert!(local.grant_review().is_some());
    assert!(paired.grant_review().is_none());
    assert_eq!((&local.id, local.round), (&paired.id, paired.round));
    let id = local.id.as_str();
    for change in [false, true] {
        let update = |card: &Card| {
            if change {
                Update::Changed(Box::new(card.clone()))
            } else {
                Update::All(vec![card.clone()])
            }
        };
        for paired_first in [false, true] {
            let mut approvals = Approvals::default();
            if paired_first {
                assert!(approvals.apply_there("paired", update(&paired)));
                assert_eq!(approvals.cards[id], paired);
                assert_eq!(approvals.computer_of(id), Some("paired"));
                assert!(approvals.apply(update(&local)));
            } else {
                assert!(approvals.apply(update(&local)));
                approvals.apply_there("paired", update(&paired));
            }
            let observation = approvals.observed[id];
            assert!(!approvals.apply_there("paired", Update::Removed(id.into())));
            let mut closed = paired.clone();
            closed.state = "answered".into();
            assert!(!approvals.apply_there("paired", Update::Changed(Box::new(closed))));
            approvals.apply_there("paired", Update::All(Vec::new()));
            assert!(approvals.apply_there("paired", Update::Failed("link lost".into())));
            assert!(approvals.keep_computers(|_| false));
            assert_eq!(approvals.cards[id], local);
            assert_eq!(approvals.computer_of(id), None);
            assert_eq!(approvals.observed[id], observation);
            assert!(approvals.apply(Update::Removed(id.into())));
            assert!(approvals.cards.is_empty());
        }
    }
}

#[test]
fn list_get_and_watch_share_checked_grant_reviews_without_copying_their_facts() {
    let served = served();
    let mut count = 0;
    for (index, rows) in [37, 2, 1].into_iter().enumerate() {
        let case = &served["cases"][index];
        let reply = &case["list"]["reply"];
        let (listed, _, skipped) = page(&bytes(reply)).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(skipped.is_empty());
        let mut approvals = Approvals::default();
        let held = listed[0].grant_review().unwrap().clone();
        let id = listed[0].id.clone();
        assert!(approvals.apply(Update::All(listed)));
        let (relisted, _, _) = page(&bytes(reply)).unwrap();
        assert!(!approvals.apply(Update::All(relisted)));
        let (mut relisted, _, _) = page(&bytes(reply)).unwrap();
        relisted.push(checked_get(
            &json!({"elicitationId": "unrelated", "state": "pending", "options": []}),
        ));
        assert!(approvals.apply(Update::All(relisted)));
        let snapshot = approvals.cards[&id].clone();
        assert!(Arc::ptr_eq(&held, snapshot.grant_review().unwrap()));

        let got = checked_get(&case["get"]["reply"]);
        let (mut cursor, mut updated) = (None, 0);
        for event in case["watch"]["items"].as_array().unwrap() {
            if let Some(update) = item(&bytes(event)).unwrap().advance(&mut cursor) {
                approvals.apply_watch_event(None, None, update);
                updated += 1;
            }
        }
        assert_eq!(updated, 1);
        let watched = &approvals.cards[&id];
        assert!(Arc::ptr_eq(&held, watched.grant_review().unwrap()));
        for card in [&snapshot, &got, watched] {
            assert_eq!(
                card.grant_review().unwrap().records()[0].row_facts().len(),
                rows
            );
            assert_eq!(card.grant_review(), Some(&held));
            assert!(card.options.is_empty() && !card.can_grant());
            count += 1;
        }

        let (mut cursor, mut legacy) = (None, 0);
        for event in case["old_watch"]["items"].as_array().unwrap() {
            if let Some(WatchEvent::Changed { card, .. }) =
                item(&bytes(event)).unwrap().advance(&mut cursor)
            {
                let review = card.grant_review().unwrap();
                assert_eq!(
                    review.records()[0].payload_kind(),
                    crate::grant_review::PayloadKind::V1
                );
                assert_eq!(review.records()[0].card().rows.len(), 1);
                legacy += 1;
            }
        }
        assert_eq!(legacy, 1);
    }
    assert_eq!(count, 9);
}

#[test]
fn only_get_unwraps_a_card_and_a_grant_marker_beats_a_result_field() {
    let mut record = served()["cases"][2]["get"]["reply"]["result"].take();
    let wrapped = json!({"result": record});
    let bare = checked_get(&record);
    assert!(bare.grant_review().is_some());
    assert_eq!(bare, checked_get(&wrapped));
    let (listed, _, skipped) = page(&bytes(&json!({"result": {"records": [wrapped]}}))).unwrap();
    assert!(listed.is_empty());
    assert_eq!(skipped.len(), 1);
    assert_eq!(
        item(&bytes(
            &json!({"type": "changed", "cursor": 1, "card": wrapped})
        ))
        .unwrap(),
        Item::Skipped {
            cursor: json!(1),
            id: None
        }
    );

    let ordinary = json!({"elicitationId": "other", "state": "pending", "options": []});
    assert_eq!(
        checked_get(&ordinary),
        checked_get(&json!({"result": ordinary}))
    );
    assert_eq!(
        page(&bytes(&json!({"records": [ordinary]})))
            .unwrap()
            .0
            .len(),
        1
    );
    record["result"] = ordinary;
    unreviewable(&checked_get(&record), &bare.id, 0);
    let (listed, _, _) = page(&bytes(&json!({"records": [record]}))).unwrap();
    unreviewable(&listed[0], &bare.id, 0);
    let Item::Changed { card, .. } =
        item(&bytes(&json!({"type": "changed", "card": record}))).unwrap()
    else {
        panic!("the grant-bearing object must replace its earlier review");
    };
    unreviewable(&card, &bare.id, 0);
}

#[test]
fn a_list_or_watch_record_never_takes_its_vault_fields_from_a_nested_reply() {
    let served: Value = serde_json::from_str(fixture!(
        "cingulate-desktop-paired-vault-cards-v1/secret-use-get-reply.json"
    ))
    .unwrap();
    let secret = &served["result"];
    let ordinary = json!({"elicitationId": "other", "state": "pending", "options": []});
    let checked = checked_get(&served);
    assert!(matches!(checked.vault.as_ref(), Some(Ok(_))));
    for (record, nested) in [(secret, &ordinary), (&ordinary, secret)] {
        let expected = checked_get(record);
        let mut row = record.clone();
        row["result"] = nested.clone();
        let (listed, _, skipped) = page(&bytes(&json!({"records": [row]}))).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(listed.len(), 1);
        let Item::Changed { card, .. } = item(&bytes(&json!({
            "type": "changed", "cursor": 1, "card": row
        })))
        .unwrap() else {
            panic!("the change lost its outer record")
        };
        for read in [&listed[0], card.as_ref()] {
            assert_eq!(read.id, expected.id);
            assert!(
                read.vault == expected.vault,
                "vault fields came from result"
            );
        }
    }
}

#[test]
fn duplicate_keys_are_refused_in_raw_get_list_and_watch_cards() {
    let record = served()["cases"][2]["get"]["reply"]["result"].take();
    let original = serde_json::to_string(&record).unwrap();
    let id = record["elicitationId"].as_str().unwrap();
    assert!(
        card_from_bytes(original.as_bytes())
            .unwrap()
            .grant_review()
            .is_some()
    );
    for (needle, replacement) in [
        (
            r#""kind":"grant""#,
            r#""kind":"different","ki\u006ed":"grant""#,
        ),
        (r#""grant":{"#, r#""grant":null,"grant":{"#),
        (
            r#""onExpiry":"deny""#,
            r#""onExpiry":"allow","onExpiry":"deny""#,
        ),
        (
            r#""effect":"grant""#,
            r#""effect":"decline","effect":"grant""#,
        ),
        (r#""clash":false"#, r#""clash":true,"clash":false"#),
    ] {
        let raw = duplicate(&original, needle, replacement);
        let get = format!(r#"{{"result":{raw}}}"#);
        let got = card_from_bytes(get.as_bytes())
            .unwrap_or_else(|error| panic!("a duplicate {needle} keeps its identity: {error}"));
        unreviewable(&got, id, 0);
        let listed = format!(r#"{{"result":{{"records":[{raw}]}}}}"#);
        let (cards, _, skipped) = page(listed.as_bytes()).unwrap();
        assert!(skipped.is_empty());
        unreviewable(&cards[0], id, 0);
        let change = format!(r#"{{"type":"changed","cursor":7,"card":{raw}}}"#);
        let Item::Changed { card, cursor, .. } = item(change.as_bytes()).unwrap() else {
            panic!("a duplicate {needle} must replace the review");
        };
        assert_eq!(cursor, 7);
        unreviewable(&card, id, 0);
    }
}

#[test]
fn a_bad_change_replaces_the_review_and_reconnect_uses_its_cursor() {
    let record = served()["cases"][2]["get"]["reply"]["result"].take();
    let mut neighbour = record.clone();
    neighbour["elicitationId"] = json!("neighbour");
    let mut approvals = Approvals::default();
    let good = checked_get(&record);
    approvals.apply(Update::All(vec![good.clone(), checked_get(&neighbour)]));
    let held = approvals.cards["neighbour"].grant_review().unwrap().clone();

    let mut cursor = Some(json!({"instance": "recorded", "seq": 1}));
    let at = json!({"instance": "recorded", "seq": 2});
    let mut bad = record.clone();
    bad["round"] = json!(2);
    bad["options"] = json!("not options");
    let event = bytes(&json!({"type": "changed", "cursor": at, "card": bad}));
    let update = item(&event).unwrap().advance(&mut cursor).unwrap();
    assert!(matches!(update, WatchEvent::Changed { .. }));
    assert!(approvals.apply_watch_event(None, None, update));
    assert_eq!(
        watch_params(cursor.as_ref(), Features::default())["cursor"],
        at
    );
    assert_eq!(approvals.cards.len(), 2);
    unreviewable(&approvals.cards[&good.id], &good.id, 2);
    assert!(Arc::ptr_eq(
        &held,
        approvals.cards["neighbour"].grant_review().unwrap()
    ));
    assert!(approvals.failed.is_none());

    let earlier = watch_params(cursor.as_ref(), Features::default());
    let event = bytes(&json!({"type": "changed", "card": {"state": "pending"}}));
    assert!(matches!(
        item(&event).unwrap().advance(&mut cursor),
        Some(WatchEvent::Retire(None))
    ));
    assert_eq!(watch_params(cursor.as_ref(), Features::default()), earlier);
    let at = json!({"instance": "recorded", "seq": 3});
    let event = bytes(&json!({"type": "changed", "cursor": at, "card": null}));
    assert!(matches!(
        item(&event).unwrap().advance(&mut cursor),
        Some(WatchEvent::Retire(None))
    ));
    assert_eq!(
        watch_params(cursor.as_ref(), Features::default())["cursor"],
        at
    );
}

#[test]
fn bad_pending_records_keep_only_unambiguous_identity() {
    let good = served()["cases"][2]["get"]["reply"]["result"].take();
    let id = good["elicitationId"].as_str().unwrap();
    for (key, value) in [
        ("grant", Value::Null),
        ("options", json!([])),
        ("kind", json!("vault_access")),
        ("requesterLabel", json!("operator:claustrum")),
    ] {
        let mut bad = good.clone();
        bad[key] = value;
        bad["round"] = json!(3);
        let (cards, _, skipped) = page(&bytes(&json!({"records": [good, bad]}))).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(cards.len(), 2);
        assert!(cards[0].grant_review().is_some());
        unreviewable(&cards[1], id, 3);
        let mut approvals = Approvals::default();
        approvals.apply(Update::All(cards));
        unreviewable(&approvals.cards[id], id, 3);
    }

    // The question is the review's own, so a title that can't be read takes
    // nothing from the card.
    let mut untitled = good.clone();
    untitled["title"] = json!(["not text"]);
    let read = card_from_bytes(&bytes(&untitled)).unwrap();
    let title = read.grant_review().unwrap().title();
    assert_eq!(json!(title), good["title"]);

    for (key, value) in [
        ("elicitationId", json!(" ")),
        ("state", Value::Null),
        ("state", json!("unknown-state")),
        ("round", Value::Null),
        ("round", json!(-1)),
        ("round", json!(super::super::sealed::MAX_ROUND + 1)),
    ] {
        let mut bad = good.clone();
        bad[key] = value;
        assert!(card_from_bytes(&bytes(&bad)).is_err(), "accepted bad {key}");
        let (cards, _, skipped) = page(&bytes(&json!({"records": [bad]}))).unwrap();
        assert!(cards.is_empty());
        assert_eq!(skipped.len(), 1);
    }
    let raw = serde_json::to_string(&good).unwrap();
    let raw = duplicate(
        &raw,
        r#""elicitationId":"#,
        r#""elicitationId":"other","elicitationId":"#,
    );
    assert!(card_from_bytes(raw.as_bytes()).is_err());
}

#[test]
fn checked_get_preserves_the_four_ordered_lifetime_examples() {
    let served = served();
    let cases = served["cases"].as_array().unwrap();
    let lifetime = &cases[cases.len() - 4..];
    let first = checked_get(&lifetime[0]["get"]["reply"]);
    let delivery = 1_800_000_600_000_i64;
    for (index, (name, ttl, answer)) in [
        ("lifetime-omitted", None, delivery),
        ("refresh-omitted", None, delivery),
        ("refresh-past-delivery", Some(599_001), delivery),
        ("refresh-within-delivery", Some(300_000), 1_800_000_301_000),
    ]
    .into_iter()
    .enumerate()
    {
        let case = &lifetime[index];
        assert_eq!(case["case"], name);
        assert_eq!(case["file"]["params"]["expires_in_ms"].as_i64(), ttl);
        let current = checked_get(&case["get"]["reply"]);
        assert_eq!(current.id, first.id);
        assert_eq!(current.round, first.round);
        let review = current.grant_review().unwrap();
        assert_eq!(review.deliver_until_ms(), delivery);
        assert_eq!(review.expires_at_ms(), answer);
        assert_eq!(current.expires_at, Some(answer));
        if index == 2 {
            let attempted = case["now_ms"].as_i64().unwrap() + ttl.unwrap();
            assert_eq!(attempted, delivery + 1);
            assert_eq!(
                case["file"]["reply"]["error"]["code"],
                "elicitation_invalid_request"
            );
            assert_eq!(case["get"]["reply"], lifetime[1]["get"]["reply"]);
            let mut bad = case["get"]["reply"].clone();
            bad["result"]["expiresAtMs"] = json!(attempted);
            unreviewable(&checked_get(&bad), &first.id, first.round);
        }
        if index == 3 {
            assert_ne!(current, first);
            assert_eq!(
                review.records()[0].card(),
                first.grant_review().unwrap().records()[0].card()
            );
        } else {
            assert_eq!(current, first);
        }
    }
}
