use serde_json::{Value, json};

use super::super::tests::inventory_of_reply;
use super::super::{Effect, Holder, InventoryRead, Progress, RemovalWord, inventory};
use super::*;

use super::super::recorded::{LISTS, recording};

/// The one row of a recording, to build other rows from.
pub(in crate::wire::permissions) fn row_of(name: &str) -> Value {
    recording(name)["reply"]["modules"][0]["grants"][0].clone()
}

/// A list of `plexus`'s rows, read.
pub(in crate::wire::permissions) fn listed(rows: Vec<Value>) -> (Vec<Grant>, Vec<String>) {
    let reply = json!({
        "modules": [{"module": "plexus", "status": "ok", "grants": rows}],
        "version": "v",
    });
    match inventory(&reply).unwrap() {
        (InventoryRead::Full(inventory), lines) => (inventory.grants, lines),
        (other, _) => panic!("not a whole inventory: {other:?}"),
    }
}

/// An ordinary grant of `plexus`'s, with no `fleet` or `revoke`.
fn ordinary(id: &str) -> Value {
    json!({
        "id": id,
        "module": "plexus",
        "holder": {"kind": "agent", "agent_id": "agent-alf"},
        "subject_label": "Notes",
        "scope_label": "read your notes",
    })
}

/// A shared row like the recorded one, under another grant and id, which
/// nothing in these tests should flag.
fn other_shared() -> Value {
    let mut row = row_of("applied");
    row["id"] = "other-row".into();
    row["fleet"]["grant_id"] = "000000000000000000000000000000ff".into();
    row
}

fn flaw(grant: &Grant) -> Option<Flaw> {
    grant.shared.as_ref().expect("a shared row").flaw
}

#[test]
fn every_pinned_list_reads_as_recorded_with_each_shared_row_usable() {
    for (name, text) in LISTS {
        let case: Value = serde_json::from_str(text).unwrap();
        let (read, lines) = inventory(&case["reply"]).unwrap();
        assert!(lines.is_empty(), "{name}: {lines:?}");
        let InventoryRead::Full(held) = read else {
            panic!("{name}: not a whole inventory")
        };
        assert_eq!(held.version, case["reply"]["version"], "{name}");
        let rows = case["reply"]["modules"][0]["grants"].as_array().unwrap();
        assert_eq!(held.grants.len(), rows.len(), "{name}: no row is dropped");
        for (grant, row) in held.grants.iter().zip(rows) {
            let shared = grant.shared.as_ref().expect("every recorded row is shared");
            assert_eq!(shared.flaw, None, "{name}");
            assert!(
                !grant.aliased && !grant.flagged() && !grant.ordinary(),
                "{name}"
            );
            assert_eq!(
                (grant.module.as_str(), grant.id.as_str()),
                ("plexus", "provider-row")
            );
            assert_eq!(shared.grant_id, row["fleet"]["grant_id"], "{name}");
            assert_eq!(
                shared.record_digest, row["fleet"]["record_digest"],
                "{name}"
            );
            assert_eq!(shared.row_key, row["fleet"]["row_key"], "{name}");
            assert_eq!(
                shared.revoke_all,
                row["fleet"]["revoke_all"] == true,
                "{name}"
            );
            let ids: Vec<&str> = shared
                .computers
                .iter()
                .map(|computer| computer.machine_id.as_str())
                .collect();
            let recorded: Vec<&str> = row["fleet"]["computers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|computer| computer["machine_id"].as_str().unwrap())
                .collect();
            assert_eq!(ids, recorded, "{name}: every computer, in order");
            assert_eq!(
                shared.removal.is_some(),
                row.get("revoke").is_some(),
                "{name}"
            );
            assert_eq!(shared.occurrence, 0, "{name}");
        }
    }
}

#[test]
fn a_computer_reads_its_name_source_state_reason_time_revision_and_marker() {
    let rows = inventory_of_reply(&recording("mixed-outcomes")["reply"]).grants;
    let computers = &rows[0].shared.as_ref().unwrap().computers;
    assert_eq!(
        computers[0],
        Computer {
            machine_id: "0000000000000000000000000000000a".into(),
            name: Some("My Computer".into()),
            name_source: Some("paired".into()),
            state: State::Refused,
            reason: Some("policy_denied".into()),
            result_at_ms: Some(1_700_000_000_012),
            revision: Some(7),
            this_computer: true,
        }
    );
    assert_eq!(
        (computers[1].state.clone(), computers[1].this_computer),
        (State::Applied, false),
        "an absent marker is not this computer"
    );
    assert_eq!(
        (
            computers[2].name_source.as_deref(),
            computers[2].state.clone(),
            computers[2].reason.as_deref(),
            computers[2].revision,
            computers[2].result_at_ms,
        ),
        (Some("unknown"), State::Unconfirmed, None, None, None)
    );

    let unavailable = inventory_of_reply(&recording("status-unavailable")["reply"]).grants;
    let shared = unavailable[0].shared.as_ref().unwrap();
    assert!(shared.status_unavailable);
    assert_eq!(shared.computers[0].state, State::Applied);
    assert!(
        !inventory_of_reply(&recording("applied")["reply"]).grants[0]
            .shared
            .as_ref()
            .unwrap()
            .status_unavailable
    );

    // States and reasons this app doesn't know are kept, never flagged.
    let mut row = row_of("applied");
    row["fleet"]["computers"][1]["state"] = "rebooting".into();
    row["fleet"]["computers"][1]["reason"] = "solar_flare".into();
    row["fleet"]["computers"][0]["this_computer"] = false.into();
    let (rows, _) = listed(vec![row]);
    let shared = rows[0].shared.as_ref().unwrap();
    assert_eq!(shared.flaw, None);
    assert_eq!(shared.computers[1].state, State::Other("rebooting".into()));
    assert_eq!(shared.computers[1].reason.as_deref(), Some("solar_flare"));
    assert!(
        shared.local().is_none(),
        "a false marker is not this computer"
    );
}

/// The recorded list row joined to the grant-card-v1 approval card names
/// the same grant as that card: the record's id and digest, its computers,
/// the holder, the provider and the row key. The card's signatures are
/// never checked here.
#[test]
fn the_joined_grant_card_names_the_same_grant_as_the_listed_row() {
    use base64::Engine as _;
    use sha2::{Digest, Sha256};

    let suite: Value = serde_json::from_str(fixture!("grant-card-v1/cases.json")).unwrap();
    let approved = &suite["cases"]["get"]["reply"]["result"]["grant"];
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(approved["record_b64url"].as_str().unwrap())
        .unwrap();
    let record: Value = serde_json::from_slice(&bytes).unwrap();
    let card = &approved["card"];

    let rows = inventory_of_reply(&recording("approved-grant-card")["reply"]).grants;
    let [grant] = rows.as_slice() else {
        panic!("one row")
    };
    let identity = grant.identity().unwrap();
    assert_eq!(identity.module, card["expert"]["issuer"]);
    assert_eq!(identity.grant_id, record["id"]);
    assert_eq!(identity.grant_id, card["expert"]["grant_id"]);
    assert_eq!(identity.record_digest, hex::encode(Sha256::digest(&bytes)));
    assert_eq!(identity.row_key, card["rows"][0]["row_key"]);
    assert_eq!(identity.occurrence, 0);
    assert_eq!(
        grant.holder,
        Holder::Agent {
            id: card["rows"][0]["holder"]["id"].as_str().unwrap().into(),
            workers: false,
        }
    );
    let machines: Vec<&str> = grant
        .shared
        .as_ref()
        .unwrap()
        .computers
        .iter()
        .map(|computer| computer.machine_id.as_str())
        .collect();
    let recorded: Vec<&str> = record["computers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    assert_eq!(machines, recorded);
    assert!(grant.flaw_free());
}

impl Grant {
    /// A usable shared row: shared, and nothing flags it.
    fn flaw_free(&self) -> bool {
        self.shared.is_some() && !self.flagged()
    }
}

/// Each way a shared row can be unusable flags it, keeps it under the
/// module that listed it, and leaves its neighbours alone: an ordinary
/// grant and a usable shared grant.
#[test]
fn a_shared_row_is_flagged_for_each_way_it_cant_be_acted_on() {
    let base = row_of("applied");
    let edit = |change: &dyn Fn(&mut Value)| {
        let mut row = base.clone();
        change(&mut row);
        row
    };
    let cases: Vec<(&str, Value, Flaw)> = vec![
        (
            "null fleet",
            edit(&|r| r["fleet"] = Value::Null),
            Flaw::Damaged,
        ),
        (
            "fleet of the wrong kind",
            edit(&|r| r["fleet"] = "all".into()),
            Flaw::Damaged,
        ),
        (
            "empty fleet",
            edit(&|r| r["fleet"] = json!({})),
            Flaw::Damaged,
        ),
        (
            "fleet without its grant",
            edit(&|r| r["fleet"]["grant_id"] = "".into()),
            Flaw::Damaged,
        ),
        (
            "computers of the wrong kind",
            edit(&|r| r["fleet"]["computers"] = json!({})),
            Flaw::Damaged,
        ),
        (
            "a computer without its id",
            edit(&|r| r["fleet"]["computers"][1]["machine_id"] = Value::Null),
            Flaw::Damaged,
        ),
        (
            "a computer without its state",
            edit(&|r| {
                r["fleet"]["computers"][1]
                    .as_object_mut()
                    .unwrap()
                    .remove("state");
            }),
            Flaw::Damaged,
        ),
        (
            "a revision of the wrong kind",
            edit(&|r| r["fleet"]["computers"][1]["revision"] = "7".into()),
            Flaw::Damaged,
        ),
        (
            "a marker of the wrong kind",
            edit(&|r| r["fleet"]["computers"][0]["this_computer"] = "yes".into()),
            Flaw::Damaged,
        ),
        (
            "a legacy marker of the wrong kind",
            edit(&|r| r["revoke_pending"] = true.into()),
            Flaw::Damaged,
        ),
        (
            "null revoke",
            edit(&|r| r["revoke"] = Value::Null),
            Flaw::Damaged,
        ),
        (
            "revoke without its scope",
            edit(&|r| r["revoke"] = json!({})),
            Flaw::Damaged,
        ),
        (
            "a removal record without its digest",
            edit(&|r| r["revoke"] = json!({"scope": "all_computers", "record": {"id": "c"}})),
            Flaw::Damaged,
        ),
        (
            "no inner module",
            edit(&|r| {
                r.as_object_mut().unwrap().remove("module");
            }),
            Flaw::Damaged,
        ),
        (
            "another inner module",
            edit(&|r| r["module"] = "claustrum".into()),
            Flaw::OtherModule,
        ),
        (
            "a denial",
            edit(&|r| r["effect"] = "deny".into()),
            Flaw::NotAllow,
        ),
        (
            "an unknown effect",
            edit(&|r| r["effect"] = "ask_twice".into()),
            Flaw::NotAllow,
        ),
        (
            "a scoped revoke without fleet",
            edit(&|r| {
                r.as_object_mut().unwrap().remove("fleet");
                r["revoke"] = json!({"scope": "this_computer"});
            }),
            Flaw::RemovalWithoutFleet,
        ),
        (
            "an unknown removal scope",
            edit(&|r| r["revoke"] = json!({"scope": "everywhere"})),
            Flaw::UnknownRemovalScope,
        ),
        (
            "no computers",
            edit(&|r| r["fleet"]["computers"] = json!([])),
            Flaw::NoComputers,
        ),
        (
            "a computer listed twice",
            edit(&|r| {
                r["fleet"]["computers"][1]["machine_id"] =
                    "0000000000000000000000000000000a".into();
            }),
            Flaw::DuplicateComputer,
        ),
        (
            "a removal listing a computer twice",
            edit(&|r| {
                let first = r["fleet"]["computers"][1].clone();
                r["revoke"] =
                    json!({"scope": "all_computers", "computers": [first.clone(), first]});
            }),
            Flaw::DuplicateComputer,
        ),
        (
            "two computers marked as this one",
            edit(&|r| r["fleet"]["computers"][1]["this_computer"] = true.into()),
            Flaw::ManyLocal,
        ),
        (
            "a removal naming a computer the grant wasn't sent to",
            edit(&|r| {
                let mut stranger = r["fleet"]["computers"][1].clone();
                stranger["machine_id"] = "0000000000000000000000000000000f".into();
                r["revoke"] = json!({"scope": "all_computers", "computers": [stranger]});
            }),
            Flaw::OutsideFleet,
        ),
    ];
    for (case, row, expected) in cases {
        let (rows, lines) = listed(vec![ordinary("neighbour"), row, other_shared()]);
        assert_eq!(rows.len(), 3, "{case}: never dropped");
        assert_eq!(
            rows[1].module, "plexus",
            "{case}: under the module that listed it"
        );
        assert_eq!(flaw(&rows[1]), Some(expected), "{case}");
        assert!(rows[1].flagged() && !rows[1].ordinary(), "{case}");
        assert!(
            rows[0].ordinary() && !rows[0].flagged(),
            "{case}: neighbour"
        );
        assert!(rows[2].flaw_free(), "{case}: the usable shared row");
        assert_eq!(lines.len(), 1, "{case}: {lines:?}");
        assert!(!lines[0].contains('{'), "{case}: no payload in {lines:?}");
    }
}

/// A shared row that can't be read at all keeps what it could read: its id
/// when it has one, and the names `fleet` gives, so two of them still have
/// keys of their own.
#[test]
fn an_unreadable_shared_row_is_kept_with_a_key_of_its_own() {
    let mut nameless = row_of("applied");
    nameless.as_object_mut().unwrap().remove("id");
    let mut broken = row_of("applied");
    broken["fleet"]["computers"] = "lost".into();
    let (rows, _) = listed(vec![nameless, broken]);
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].id.as_str(), flaw(&rows[0])),
        ("", Some(Flaw::Damaged))
    );
    let identity = rows[1].identity().unwrap();
    assert_eq!(flaw(&rows[1]), Some(Flaw::Damaged));
    assert_eq!(
        (identity.grant_id.as_str(), identity.row_key.as_str()),
        (
            "00000000000000000000000000000002",
            "computer|connection:example|*"
        )
    );
    assert_ne!(rows[0].identity(), rows[1].identity());
}

/// Two rows of one module with one id, one of them shared, can't be told
/// apart by a removal: both are flagged, even the ordinary-looking one,
/// while an unrelated row and the same id in another module stay usable.
#[test]
fn a_shared_rows_id_reused_in_its_module_flags_every_row_with_that_id() {
    let shared = row_of("applied");
    let alias = ordinary("provider-row");
    let mut elsewhere = ordinary("provider-row");
    elsewhere["module"] = "claustrum".into();
    let reply = json!({
        "modules": [
            {"module": "plexus", "status": "ok",
             "grants": [shared, alias, ordinary("neighbour")]},
            {"module": "claustrum", "status": "ok", "grants": [elsewhere]},
        ],
        "version": "v",
    });
    let (InventoryRead::Full(held), lines) = inventory(&reply).unwrap() else {
        panic!("a whole inventory")
    };
    let rows = held.grants;
    assert_eq!(rows.len(), 4);
    assert!(rows[0].aliased && rows[0].flagged());
    assert!(rows[1].aliased && rows[1].flagged() && !rows[1].ordinary());
    assert!(rows[1].shared.is_none(), "still not shared");
    assert!(rows[2].ordinary(), "the unrelated neighbour");
    assert!(rows[3].ordinary(), "the same id in another module");
    assert_eq!(
        lines,
        ["plexus: 2 rows share the id provider-row; none can be removed alone"]
    );

    // Two ordinary rows with one id stay as they always were.
    let (rows, lines) = listed(vec![ordinary("twin"), ordinary("twin")]);
    assert!(rows.iter().all(Grant::ordinary) && lines.is_empty());
}

/// A shared row naming another module, and one naming none beside an
/// ordinary row of its id, are both kept and flagged; the ordinary row is
/// flagged by the shared one, and the unrelated neighbour stays usable.
#[test]
fn rows_whose_inner_module_differs_or_is_missing_are_kept_and_flagged() {
    let mut other = row_of("applied");
    other["module"] = "claustrum".into();
    let mut lost = row_of("applied");
    lost["id"] = "lost".into();
    lost.as_object_mut().unwrap().remove("module");
    let (rows, _) = listed(vec![other, lost, ordinary("lost"), ordinary("neighbour")]);
    assert_eq!(rows.len(), 4, "never dropped");
    assert_eq!(flaw(&rows[0]), Some(Flaw::OtherModule));
    assert_eq!(rows[0].module, "plexus");
    assert_eq!(flaw(&rows[1]), Some(Flaw::Damaged));
    assert_eq!(
        (rows[1].module.as_str(), rows[1].id.as_str()),
        ("plexus", "lost")
    );
    assert!(rows[2].aliased && rows[2].flagged());
    assert!(rows[3].ordinary());
}

/// Shared denials and answers this app doesn't know are flagged, beside an
/// ordinary denial, which stays as it was, and a usable shared grant.
#[test]
fn shared_denials_are_flagged_and_an_ordinary_denial_is_not() {
    let mut deny = row_of("applied");
    deny["id"] = "deny-row".into();
    deny["effect"] = "deny".into();
    let mut odd = row_of("applied");
    odd["id"] = "odd-row".into();
    odd["effect"] = "ask_twice".into();
    let mut refusal = ordinary("ordinary-deny");
    refusal["effect"] = "deny".into();
    let (rows, _) = listed(vec![deny, odd, refusal, row_of("applied")]);
    assert_eq!(flaw(&rows[0]), Some(Flaw::NotAllow));
    assert_eq!(flaw(&rows[1]), Some(Flaw::NotAllow));
    assert_eq!(rows[1].effect, Effect::Unknown("ask_twice".into()));
    assert!(rows[2].ordinary() && rows[2].effect == Effect::Deny);
    assert!(rows[3].flaw_free());
}

/// Identical flagged rows count apart, so each keeps an identity, and
/// malformed targets do too.
#[test]
fn identical_flagged_rows_are_told_apart_by_their_occurrence() {
    let mut malformed = row_of("applied");
    malformed["fleet"] = Value::Null;
    let (rows, _) = listed(vec![
        row_of("applied"),
        row_of("applied"),
        malformed.clone(),
        malformed,
    ]);
    let identities: Vec<Identity> = rows.iter().map(|g| g.identity().unwrap()).collect();
    assert!(rows.iter().all(Grant::flagged));
    assert_eq!(
        identities
            .iter()
            .map(|identity| identity.occurrence)
            .collect::<Vec<_>>(),
        [0, 1, 0, 1]
    );
    for (at, identity) in identities.iter().enumerate() {
        assert!(
            identities[at + 1..].iter().all(|other| other != identity),
            "each row has its own identity"
        );
    }
}

#[test]
fn a_removal_on_every_computer_needs_its_record_to_confirm_any() {
    let awaiting = inventory_of_reply(&recording("kept-awaiting-removal-record")["reply"]);
    let Some(Removing::AllComputers(removal)) = awaiting.grants[0].removing() else {
        panic!("a removal on every computer")
    };
    assert_eq!(removal.record, None);
    assert_eq!(removal.computers.len(), 2);

    // Applied answers without the record still confirm nothing.
    let mut row = row_of("kept-awaiting-removal-record");
    for computer in row["revoke"]["computers"].as_array_mut().unwrap() {
        computer["state"] = "applied".into();
        computer["revision"] = 1.into();
    }
    let (rows, _) = listed(vec![row]);
    let Some(Removing::AllComputers(removal)) = rows[0].removing() else {
        panic!("a removal on every computer")
    };
    let machines = frozen(&rows[0]);
    let mut progress = Progress::default();
    progress.fold(removal, &machines).unwrap();
    assert!(
        machines
            .iter()
            .all(|machine| progress.word(machine) == RemovalWord::Pending)
    );

    let applied = inventory_of_reply(&recording("removal-applied")["reply"]);
    let Some(Removing::AllComputers(removal)) = applied.grants[0].removing() else {
        panic!("a removal on every computer")
    };
    let machines = frozen(&applied.grants[0]);
    let mut progress = Progress::default();
    progress.fold(removal, &machines).unwrap();
    assert!(progress.complete());
    assert!(
        machines
            .iter()
            .all(|machine| progress.word(machine) == RemovalWord::Removed)
    );
}

/// The machine ids a shared row's grant was sent to.
pub(in crate::wire::permissions) fn frozen(grant: &Grant) -> BTreeSet<String> {
    grant
        .shared
        .as_ref()
        .unwrap()
        .computers
        .iter()
        .map(|computer| computer.machine_id.clone())
        .collect()
}

/// A removal kept on this computer proves it for the one computer marked
/// as this one, and for no other; without a single such computer it stays
/// unresolved.
#[test]
fn a_kept_local_removal_proves_it_only_for_the_one_local_computer() {
    let kept = inventory_of_reply(&recording("kept-local-removal")["reply"]);
    assert_eq!(
        kept.grants[0].removing(),
        Some(Removing::ThisComputer(Some(
            "0000000000000000000000000000000a"
        )))
    );
    let removal = kept.grants[0]
        .shared
        .as_ref()
        .unwrap()
        .removal
        .as_ref()
        .unwrap();
    assert_eq!(
        (
            removal.record.as_ref(),
            removal.computers.len(),
            removal.complete
        ),
        (None, 0, false)
    );

    let mut row = row_of("kept-local-removal");
    row["fleet"]["computers"][0]
        .as_object_mut()
        .unwrap()
        .remove("this_computer");
    let (rows, _) = listed(vec![row]);
    assert_eq!(flaw(&rows[0]), None);
    assert_eq!(rows[0].removing(), Some(Removing::ThisComputer(None)));
}

#[test]
fn a_local_removal_still_waiting_does_not_prove_it_finished() {
    let mut live = row_of("kept-local-removal");
    live["revoke_pending"] = json!({"requested_at_ms": 1_060_001});
    let (rows, _) = listed(vec![live]);
    assert!(rows[0].revoke_pending);
    assert!(!matches!(
        rows[0].removing(),
        Some(Removing::ThisComputer(Some(_)))
    ));
}

#[test]
fn a_local_removal_cannot_be_confirmed_by_another_computers_answer() {
    let mut wrong = row_of("kept-local-removal");
    wrong["revoke"]["computers"] = json!([wrong["fleet"]["computers"][1]]);
    let (rows, _) = listed(vec![wrong]);
    assert!(
        rows[0].flagged(),
        "the removal should be unreadable, not local success"
    );
}

#[test]
fn a_blank_target_is_not_a_usable_grant() {
    for path in [
        "/id",
        "/fleet/grant_id",
        "/fleet/record_digest",
        "/fleet/row_key",
        "/fleet/computers/0/machine_id",
    ] {
        let mut damaged = row_of("applied");
        *damaged.pointer_mut(path).unwrap() = json!(" ");
        let (rows, _) = listed(vec![damaged, ordinary("intact")]);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].flagged(), "{path}");
        assert!(rows[1].ordinary());
    }
}

/// The legacy marker on a shared row is a removal with no stated scope.
/// A later read of the same row with a scoped `revoke` and no marker reads
/// that removal. The two never come together: a row with both is flagged,
/// keeps no removal, and reads as unscoped, never as a confirmed one.
#[test]
fn the_legacy_marker_on_a_shared_row_reads_as_a_removal_of_no_scope() {
    let marker = json!({"requested_at_ms": 1_060_000});
    let mut marked = row_of("applied");
    marked["revoke_pending"] = marker.clone();
    let (rows, _) = listed(vec![marked]);
    assert!(rows[0].revoke_pending && rows[0].flaw_free());
    assert_eq!(rows[0].removing(), Some(Removing::Unscoped));
    let (rows, _) = listed(vec![row_of("kept-removal-in-progress")]);
    assert!(!rows[0].revoke_pending && rows[0].flaw_free());
    assert!(matches!(
        rows[0].removing(),
        Some(Removing::AllComputers(_))
    ));

    for name in [
        "kept-removal-in-progress",
        "removal-applied",
        "kept-local-removal",
    ] {
        let mut both = row_of(name);
        both["revoke_pending"] = marker.clone();
        let (rows, _) = listed(vec![both]);
        assert_eq!(flaw(&rows[0]), Some(Flaw::Contradictory), "{name}");
        assert_eq!(rows[0].shared.as_ref().unwrap().removal, None, "{name}");
        assert_eq!(rows[0].removing(), Some(Removing::Unscoped), "{name}");
    }

    let plain = inventory_of_reply(&recording("applied")["reply"]);
    assert_eq!(plain.grants[0].removing(), Some(Removing::None));
    let (rows, _) = listed(vec![ordinary("neighbour")]);
    assert_eq!(
        rows[0].removing(),
        None,
        "an ordinary row has no shared removal"
    );
}

/// A removal kept on this computer is its scope alone; anything beside it,
/// even empty or null, makes it malformed.
#[test]
fn a_local_removal_with_anything_beside_its_scope_is_malformed() {
    let record = json!({"id": "0000000000000000000000000000000c", "digest": "b4"});
    for (key, member) in [
        ("record", record),
        ("record", Value::Null),
        ("computers", json!([])),
        ("computers", Value::Null),
        ("complete", json!(true)),
        ("complete", json!(false)),
        ("complete", Value::Null),
    ] {
        let mut row = row_of("kept-local-removal");
        row["revoke"][key] = member.clone();
        let (rows, _) = listed(vec![row, ordinary("neighbour")]);
        assert_eq!(flaw(&rows[0]), Some(Flaw::Damaged), "{key}: {member}");
        assert!(
            !matches!(rows[0].removing(), Some(Removing::ThisComputer(Some(_)))),
            "{key}: {member}: no confirmed local removal"
        );
        assert!(rows[1].ordinary(), "{key}: {member}");
    }
}

/// Blank names of a shared row's removal and of the module that listed it
/// are damage too, while a name with spaces around real text is kept
/// exactly as sent.
#[test]
fn blank_removal_names_are_damage_and_spaced_names_are_kept_as_sent() {
    for path in [
        "/revoke/record/id",
        "/revoke/record/digest",
        "/revoke/computers/1/machine_id",
    ] {
        let mut row = row_of("kept-removal-in-progress");
        *row.pointer_mut(path).unwrap() = json!("\t ");
        let (rows, _) = listed(vec![row]);
        assert_eq!(flaw(&rows[0]), Some(Flaw::Damaged), "{path}");
    }

    let mut row = row_of("applied");
    row["module"] = " ".into();
    let reply = json!({
        "modules": [{"module": " ", "status": "ok", "grants": [row]}],
        "version": "v",
    });
    let rows = inventory_of_reply(&reply).grants;
    assert_eq!(flaw(&rows[0]), Some(Flaw::Damaged), "a blank module");

    let mut spaced = row_of("applied");
    spaced["fleet"]["row_key"] = " computer|connection:example|* ".into();
    let (rows, _) = listed(vec![spaced]);
    assert!(rows[0].flaw_free());
    assert_eq!(
        rows[0].identity().unwrap().row_key,
        " computer|connection:example|* "
    );
}

/// The grant's own descriptive scope, known or not, never flags a row.
#[test]
fn a_grants_descriptive_scope_never_flags_it() {
    let mut connection = row_of("applied");
    connection["scope"] = "connection".into();
    let mut rule = row_of("applied");
    rule["id"] = "rule-row".into();
    rule["fleet"]["grant_id"] = "000000000000000000000000000000ee".into();
    rule["scope"] = "target_rule".into();
    let (rows, _) = listed(vec![connection, rule]);
    assert!(rows.iter().all(Grant::flaw_free));
}
