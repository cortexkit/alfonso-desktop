//! Cards that carry several signed records, checked against the producer's
//! recorded five-record card and the filings its service refuses. This app
//! must refuse to review the same ones on its own, since it is what the
//! person sees and signs.

use cingulate_grant::Names;
use serde_json::json;

use super::*;
use crate::{
    permission_words::{Permission, project},
    wire::consent::{GRANT_FEATURES, card_from_bytes, grant_frame::PendingGrant},
};

/// A second after the recorded card was filed.
pub(crate) const AT: i64 = 1_800_000_001_000;

pub(crate) fn suite() -> Value {
    serde_json::from_str(fixture!("grant-card-batch-v1.1/cases.json")).unwrap()
}

/// The recorded card with its five records, as Approvals serves it.
pub(crate) fn recorded() -> Value {
    suite()["approved"]["get"]["reply"]["result"].take()
}

/// The recorded card about record `index` alone, as a card with one record.
pub(crate) fn alone(index: usize) -> Value {
    let mut outer = recorded();
    outer["grant"] = outer["grant"][RECORDS][index].take();
    outer
}

/// The recorded card with the records the filing refused as `case` had, each
/// with the rendering Approvals would have served with it.
fn refused(case: &str) -> Value {
    let suite = suite();
    let filed = suite["filing_refusals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["case"] == case)
        .unwrap_or_else(|| panic!("{case} is recorded"));
    let mut outer = recorded();
    let card = outer["grant"][RECORDS][0]["card"].take();
    outer["grant"] = filed["exchange"]["params"]["grant"].clone();
    for entry in outer["grant"][RECORDS].as_array_mut().unwrap() {
        entry["card"] = rendering(entry).unwrap_or_else(|| card.clone());
    }
    outer
}

/// The rendering of an entry's payload, or None when it can't be read.
pub(super) fn rendering(entry: &Value) -> Option<Value> {
    let bytes = RecordBytes::of(entry);
    let FleetRecord::Grant(record) = FleetRecord::decode(&bytes.record?).ok()? else {
        return None;
    };
    let Computers::Listed(computers) = &record.computers else {
        return None;
    };
    let payload = GrantPayload::decode(
        &bytes.payload?,
        RecordFacts {
            id: &record.id,
            computers,
            payload_digest: &record.payload_digest,
            issued_at_ms: record.issued_at_ms.try_into().unwrap(),
        },
    )
    .ok()?;
    Some(serde_json::to_value(render(&payload, &Names::default())).unwrap())
}

/// Changes record `index` and serves the rendering of what it now says.
pub(crate) fn edit(outer: &mut Value, index: usize, change: impl FnOnce(&mut Value, &mut Value)) {
    edit_listed_fixture(outer, index, |payload, _, record| change(payload, record));
    let entry = &mut outer["grant"][RECORDS][index];
    entry["card"] = rendering(entry).expect("the changed record can still be read");
}

/// [`edit`] for a card with one record.
pub(crate) fn edit_alone(outer: &mut Value, change: impl FnOnce(&mut Value, &mut Value)) {
    edit_fixture(outer, |payload, _, record| change(payload, record));
    let card = rendering(&outer["grant"]).expect("the changed record can still be read");
    outer["title"] = card["title"].clone();
    outer["grant"]["card"] = card;
}

fn rename(outer: &mut Value, index: usize, id: &str) {
    edit(outer, index, |payload, record| {
        payload["grant_id"] = json!(id);
        record["id"] = json!(id);
    });
}

fn give_two_rows(outer: &mut Value, index: usize) {
    edit(outer, index, |payload, _| {
        let mut second = payload["rows"][0].clone();
        second["subject"]["id"] = json!("zz-second-token");
        payload["rows"].as_array_mut().unwrap().push(second);
    });
}

fn listed(outer: &mut Value) -> &mut Vec<Value> {
    outer["grant"][RECORDS].as_array_mut().unwrap()
}

/// The recorded card with `count` records.
pub(crate) fn holding(count: usize) -> Value {
    let mut outer = recorded();
    let first = listed(&mut outer)[0].clone();
    *listed(&mut outer) = vec![first; count];
    for index in 0..count {
        rename(&mut outer, index, &format!("{:032x}", index + 1));
    }
    outer
}

pub(super) fn card(outer: &Value) -> crate::wire::consent::Card {
    card_from_bytes(&serde_json::to_vec(&json!({"result": outer})).unwrap()).unwrap()
}

/// What this app offers for the pending card `outer`: Keep and Decline
/// ("both"), "decline" alone, or "nothing".
pub(super) fn offers(outer: &Value) -> &'static str {
    let card = card(outer);
    match card.pending_grant(&card.id, AT) {
        Some(PendingGrant::Reviewed(_) | PendingGrant::Offered(_)) => "both",
        Some(PendingGrant::DeclineOnly { .. }) => "decline",
        None => "nothing",
    }
}

fn page(outer: &Value, check: impl FnOnce(Permission<'_>)) {
    let review = GrantReview::decode(outer).unwrap();
    check(project(Some(&review), &chrono::Utc).unwrap());
}

#[track_caller]
fn only_declined(what: &str, outer: &Value, error: ReviewError) {
    assert_eq!(GrantReview::decode(outer).err(), Some(error), "{what}");
    assert!(card(outer).grant_review().is_none(), "{what}: no rows");
    assert_eq!(offers(outer), "decline", "{what}");
}

#[test]
fn the_recorded_card_is_a_list_of_its_five_records_in_filing_order() {
    let outer = recorded();
    let review = GrantReview::decode(&outer).unwrap();
    assert!(review.is_bundle() && review.in_answer_scope());
    let filed: Vec<_> = outer["grant"][RECORDS]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["card"]["expert"]["grant_id"].as_str().unwrap())
        .collect();
    let read: Vec<_> = review.records().iter().map(|one| one.grant_id()).collect();
    assert_eq!(read, filed);
    // The third record is the first a computer must have received.
    assert_eq!(review.deliver_until_ms(), 1_800_000_100_000);
    assert_eq!(offers(&outer), "both");

    page(&outer, |view| {
        assert_eq!(view.title, "Keep these permissions?");
        assert_eq!(view.caption, "5 permissions · Until you revoke them");
        assert_eq!(view.grant_label, "Keep all 5 permissions");
        assert_eq!(
            view.intro,
            "These permissions move together. Check each one before you approve."
        );
        assert_eq!(
            view.delivery_note,
            "Each computer must receive this approval by 15 January 2027 at 08:01:40."
        );
        let places: Vec<_> = view.rows.iter().map(|row| row.place.as_deref()).collect();
        assert_eq!(
            places,
            ["1/5", "2/5", "3/5", "4/5", "5/5"].map(Some),
            "each row says its place"
        );
        assert_eq!(
            view.computers().collect::<Vec<_>>(),
            ["Unknown computer ‹10000000›", "Unknown computer ‹20000000›"],
            "a computer several records name is listed once"
        );
        assert!(view.lists_computers(), "beside the rows that name them");
        // Not every record is for both computers, so every row says which.
        let applies: Vec<_> = view
            .rows
            .iter()
            .map(|row| row.applies_on.as_ref().unwrap().value.as_ref())
            .collect();
        let [here, there] = ["Unknown computer ‹10000000›", "Unknown computer ‹20000000›"];
        assert_eq!(applies, [here, here, here, there, here]);
        assert!(view.rows.iter().all(|row| row.duration.is_none()));
        let details = view.details();
        assert_eq!(details.grant_ids, filed);
        assert_eq!(details.row_count(), 5);
        for index in 0..5 {
            let row = details.row(index).unwrap();
            let served = &outer["grant"][RECORDS][index]["card"]["rows"][0];
            assert_eq!(row.row_key, served["row_key"].as_str().unwrap());
        }
        assert!(details.row(5).is_none());
    });
}

#[test]
fn the_page_counts_every_row_and_says_only_what_holds_for_all_of_them() {
    // Five rows on four records, all for one computer.
    let mut outer = recorded();
    give_two_rows(&mut outer, 1);
    listed(&mut outer).remove(3);
    page(&outer, |view| {
        assert_eq!(view.caption, "5 permissions · Until you revoke them");
        assert_eq!(view.rows[2].place.as_deref(), Some("3/5"));
        assert_eq!(view.computers().len(), 1);
        assert!(view.later_warning().is_none());
        // With one list right for every row, only automations repeat it.
        let repeats: Vec<_> = view.rows.iter().map(|r| r.applies_on.is_some()).collect();
        assert_eq!(repeats, [false, false, false, true, true]);
        let last = view.details().row(4).unwrap().row_key.to_owned();
        assert!(last.contains("credential"), "{last}");
    });

    // Records that end at different times: the caption only counts.
    let mut outer = recorded();
    edit(&mut outer, 0, |payload, _| {
        payload["expires_at_ms"] = json!(1_800_100_000_000_i64);
    });
    page(&outer, |view| {
        assert_eq!(view.caption, "5 permissions");
        let durations: Vec<_> = view
            .rows
            .iter()
            .map(|row| row.duration.as_ref().unwrap().value.as_ref())
            .collect();
        let forever = "Until you revoke it";
        let until = "Until 16 January 2027 at 11:46:40";
        assert_eq!(durations, [until, forever, forever, forever, forever]);
    });

    // Only Fonsos hold these two.
    let mut outer = recorded();
    listed(&mut outer).truncate(2);
    page(&outer, |view| {
        assert_eq!(
            view.intro,
            "These permissions move together. Check what each Fonso can do before you approve."
        );
        assert_eq!(view.grant_label, "Keep all 2 permissions");
    });
}

#[test]
fn computers_named_alike_in_different_records_are_told_apart() {
    let named = |outer: &mut Value, index: usize, name: &str| {
        let card = &mut outer["grant"][RECORDS][index]["card"];
        card["computers"][0]["name"] = json!(name);
        card["computers"][0]["name_source"] = json!("paired");
        if let Some(flow) = card["rows"][0]["holder"].get_mut("flow") {
            flow["computer"] = json!({"name": name, "name_source": "paired"});
        }
    };
    let mut outer = recorded();
    for index in 0..5 {
        named(&mut outer, index, "Studio");
    }
    page(&outer, |view| {
        assert_eq!(
            view.computers().collect::<Vec<_>>(),
            ["Studio · 10000000", "Studio · 20000000"]
        );
    });
    // One computer goes by one name on the whole card.
    named(&mut outer, 1, "Laptop");
    only_declined("one computer, two names", &outer, ReviewError::Names);
}

#[test]
fn each_limit_one_over_leaves_only_decline() {
    use ReviewError::*;

    for count in [2, 32] {
        assert_eq!(offers(&holding(count)), "both", "{count} records");
    }
    for count in [1, 33] {
        only_declined(&format!("{count} records"), &holding(count), Bundle);
    }

    // 33 rows on each of two records, then as many as fit, and one more.
    let mut outer = refused("too-many-rows");
    only_declined("66 rows", &outer, Bundle);
    let pop = |outer: &mut Value, index| {
        edit(outer, index, |payload, _| {
            payload["rows"].as_array_mut().unwrap().pop();
        });
    };
    pop(&mut outer, 0);
    only_declined("65 rows", &outer, Bundle);
    pop(&mut outer, 1);
    assert_eq!(offers(&outer), "both", "64 rows");

    let mut outer = refused("too-many-computers");
    only_declined("66 computers", &outer, Bundle);
    let pop = |outer: &mut Value, index| {
        edit(outer, index, |payload, record| {
            payload["computers"].as_array_mut().unwrap().pop();
            record["computers"] = payload["computers"].clone();
        });
    };
    pop(&mut outer, 0);
    only_declined("65 computers", &outer, Bundle);
    pop(&mut outer, 1);
    assert_eq!(offers(&outer), "both", "64 computers");

    only_declined("too many bytes", &refused("too-many-bytes"), Bundle);
    let review = GrantReview::decode(&recorded()).unwrap();
    let sized = |sizes: [usize; 5]| CarrierEvidence {
        form: Form::Listed,
        records: sizes
            .map(|size| RecordBytes {
                record: Some(Vec::new()),
                payload: Some(vec![0; size]),
            })
            .into(),
        ..CarrierEvidence::default()
    };
    let at_most = sized([65_536, 65_536, 65_536, 65_535, 1]);
    assert_eq!(check_bundle(5, review.records(), &at_most), Ok(()));
    let one_over = sized([65_536, 65_536, 65_536, 65_536, 1]);
    assert_eq!(check_bundle(5, review.records(), &one_over), Err(Bundle));

    only_declined("a repeated ID", &refused("duplicate-id"), Bundle);
    // The recorded card's deadline is exactly its earliest delivery.
    let mut outer = recorded();
    outer["expiresAtMs"] = json!(1_800_000_100_001_i64);
    only_declined("a deadline past one delivery", &outer, Bundle);
}

#[test]
fn a_different_decision_in_one_record_or_in_all_leaves_only_decline() {
    let outer = refused("different-decision");
    only_declined("one asks to use", &outer, ReviewError::Bundle);

    // All agree, but on giving something new.
    let mut outer = recorded();
    outer["title"] = json!("Allow this access?");
    for index in 0..5 {
        edit(&mut outer, index, |payload, _| {
            payload["decision"] = json!("use");
        });
    }
    only_declined("all ask to use", &outer, ReviewError::Bundle);
}

#[test]
fn one_record_that_cannot_be_checked_shows_none_of_the_rows() {
    use ReviewError::*;

    only_declined("a broken record", &refused("malformed-record"), Record);
    only_declined("a broken payload", &refused("malformed-payload"), Payload);
    let other_payload = refused("payload-digest-mismatch");
    only_declined("another record's payload", &other_payload, Payload);
    // What the service wrote beside a record counts for nothing.
    let rows = |outer: &Value| -> Vec<Value> {
        let review = GrantReview::decode(outer).unwrap();
        let rows = review.rows().map(|row| serde_json::to_value(row).unwrap());
        rows.collect()
    };
    let mut outer = recorded();
    outer["grant"][RECORDS][3]["card"]["rows"][0]["sends"] = json!(["Nothing"]);
    assert_eq!(rows(&outer), rows(&recorded()));

    // What rules out declining a card with one record does so here, in
    // whichever record it is.
    assert_eq!(offers(&refused("wrong-filer")), "nothing");
    let mut outer = recorded();
    outer["elicitationId"] = outer["grant"][RECORDS][2]["card"]["expert"]["grant_id"].clone();
    assert_eq!(GrantReview::decode(&outer).err(), Some(Outer));
    assert_eq!(offers(&outer), "nothing", "a record with the card's own ID");
}

#[test]
fn a_list_beside_anything_else_is_no_card_this_app_knows() {
    for case in [
        "with-alternatives",
        "with-local-choices",
        "with-local-statement",
        "with-single-record",
        "unknown-entry-member",
    ] {
        let outer = refused(case);
        assert_eq!(
            GrantReview::decode(&outer).err(),
            Some(ReviewError::Outer),
            "{case}"
        );
        assert_eq!(offers(&outer), "nothing", "{case}");
    }
}

#[test]
fn a_change_in_any_record_makes_another_card() {
    let outer = recorded();
    let evidence = CarrierEvidence::from_outer(&outer);
    assert!(evidence.proves_equal(&CarrierEvidence::from_outer(&outer)));
    for index in 0..5 {
        let mut changed = outer.clone();
        edit(&mut changed, index, |_, record| {
            record["deliver_until_ms"] = json!(1_800_000_700_000_i64);
        });
        assert!(!evidence.proves_equal(&CarrierEvidence::from_outer(&changed)));
    }
    let mut fewer = outer.clone();
    listed(&mut fewer).pop();
    assert!(!evidence.proves_equal(&CarrierEvidence::from_outer(&fewer)));
    // Listing one record isn't the same as carrying it alone.
    let mut one = outer;
    listed(&mut one).truncate(1);
    let one = CarrierEvidence::from_outer(&one);
    assert!(!one.proves_equal(&CarrierEvidence::from_outer(&alone(0))));
}

#[test]
fn one_row_of_a_kind_not_answered_here_leaves_the_whole_card_to_the_phone() {
    let project = json!({"kind": "project", "project_root": "/work"});
    let mut outer = recorded();
    edit(&mut outer, 3, |payload, _| {
        // A credential held by a project, on the record that had a secret.
        payload["rows"][0] = json!({
            "actions": [{
                "definition_digest": "0".repeat(64),
                "effect": "read",
                "id": "notes.list",
                "label": "List notes",
            }],
            "holder": project,
            "subject": {"id": "notes", "kind": "connection"},
        });
    });
    let read = card(&outer);
    let review = read.grant_review().expect("every row can be read");
    assert_eq!(review.rows().count(), 5);
    assert!(!review.in_answer_scope());
    assert!(read.grant_on_phone_only());
    assert_eq!(offers(&outer), "nothing");
    assert!(!card(&recorded()).grant_on_phone_only());
}

#[test]
fn one_record_that_keeps_a_permission_is_answered_and_one_that_gives_it_is_not() {
    for (index, features) in [
        (0, &["grant-card", "grant-card-secrets"][..]),
        (1, &["grant-card", "grant-card-secrets"]),
        (2, &["grant-card", "grant-card-secrets"]),
        (3, &["grant-card", "grant-card-secrets"]),
        (
            4,
            &["grant-card", "grant-card-groups", "grant-card-secrets"],
        ),
    ] {
        let mut outer = alone(index);
        assert_eq!(offers(&outer), "both", "record {index}");
        assert_eq!(card(&outer).grant_answer_features(), Some(features));
        page(&outer, |view| {
            assert_eq!(view.title, "Keep these permissions?");
            assert_eq!(view.intro, "Check this permission before you approve.");
            assert_eq!(view.caption, "Permission");
            assert_eq!(view.grant_label, "Keep this permission");
            // An automation's one row names its computers itself.
            assert_eq!(view.lists_computers(), index < 2);
            assert!(view.rows[0].place.is_none());
        });

        edit_alone(&mut outer, |payload, _| {
            payload["decision"] = json!("use");
        });
        let given = card(&outer);
        assert_eq!(given.grant_review().unwrap().title(), "Allow this access?");
        assert!(given.grant_on_phone_only(), "record {index}");
        assert_eq!(offers(&outer), "nothing", "record {index}");
    }
}

#[test]
fn approvals_hides_the_card_from_a_reader_missing_any_declared_feature() {
    let suite = suite();
    let declared = json!(GRANT_FEATURES);
    assert_eq!(
        suite["approved"]["get"]["params"]["clientFeatures"],
        declared
    );
    let hidden = &suite["approved"]["old_reader"]["missing_existing_feature"];
    for exchange in hidden.as_array().unwrap() {
        assert_eq!(
            exchange["reply"]["error"]["code"], "elicitation_not_found",
            "the control: this reader isn't shown the card"
        );
        let had = exchange["params"]["clientFeatures"].as_array().unwrap();
        let missing: Vec<_> = GRANT_FEATURES
            .iter()
            .filter(|feature| !had.contains(&json!(feature)))
            .collect();
        assert_eq!(missing.len(), 1, "{had:?}");
    }
}
