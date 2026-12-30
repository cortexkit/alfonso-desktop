use alfonso_wire::wire::secrets::{Holder, decode_list};
use serde_json::{Value, json};

fn cases() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../fixtures/shown-grants-v1/routes.json"
    ))
    .unwrap()
}

#[test]
fn reported_secrets_never_belong_to_the_local_key() {
    let v = cases();
    let delivery = &v["ordinary_delivery"];
    let routes = [
        ("desktop", "desktop_checked_revoke"),
        ("phone", "phone_checked_revoke"),
    ];
    let lists = routes.into_iter().flat_map(|(route, pages)| {
        let d = &v[route];
        let list = &d["list"];
        let pages = &v[pages];
        [
            (&list["desktop"], 3, None, false),
            (&list["phone"], 3, None, false),
            (&list["authenticated_operator"]["reply"], 3, None, false),
            (
                &list["authenticated_operator"]["unavailable_reply"],
                0,
                None,
                false,
            ),
            (&d["removing"], 3, Some(1_700_000_000_000), false),
            (&pages["offline_page"], 3, Some(1_700_000_000_000), false),
            (&pages["restarted_page"], 3, Some(1_700_000_000_000), false),
            (&pages["confirmed_page"], 0, None, false),
        ]
    });
    for (reply, n, removal_time, incomplete) in lists.chain([
        (&delivery["shown_page"], 1, None, false),
        (&delivery["checked_page"], 0, None, false),
        (&v["incomplete_kept_revocations"]["reply"], 1, None, true),
    ]) {
        let decoded = decode_list(&serde_json::to_vec(reply).unwrap()).unwrap();
        let local = &decoded.secrets[0];
        assert_eq!(local.name, "deploy-key");
        assert!(local.grants.is_empty() && local.flow_grants.is_empty());
        assert_eq!(
            local.fleet_grants.as_ref().unwrap().len(),
            usize::from(incomplete)
        );
        let fleet = decoded.fleet.unwrap();
        assert_eq!(fleet.shown_grants_incomplete, incomplete);
        let shown = fleet.reported;
        assert_eq!(shown.len(), n);
        for item in &shown {
            assert_eq!(
                item.computer,
                "fed-computer:3333cccc3333cccc3333cccc3333cccc"
            );
            assert_eq!(item.grant.removing, removal_time.is_some());
            assert_eq!(item.removing_since_ms, removal_time);
            assert_ne!(item.can_revoke, item.grant.removing);
        }
        if n == 3 {
            assert!(matches!(shown[0].grant.holder, Holder::Agent { .. }));
            assert!(matches!(shown[1].grant.holder, Holder::Flow(_)));
            assert_eq!(shown[1].grant.methods, ["GET"]);
            assert!(shown[2].grant.sign_in);
        }
        if incomplete || reply == &delivery["checked_page"] {
            assert_eq!(
                fleet.other_computers.unwrap()[0].secrets[0]
                    .fleet_grants
                    .len(),
                1
            );
        }
    }
}

#[test]
fn reported_revoke_selects_one_record_even_when_the_local_key_has_the_same_name() {
    let cases = cases();
    let data = &cases["desktop"];
    let list = |r: &Value| {
        decode_list(&serde_json::to_vec(r).unwrap())
            .unwrap()
            .fleet
            .unwrap()
            .reported
    };
    let original = &data["list"]["desktop"];
    let reports = list(original);
    assert_eq!(reports.len(), 3);
    for (report, index) in reports.iter().zip([0usize, 2, 1]) {
        let (_, _, body) = report.revoke_request().unwrap();
        let sent: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(sent["method"], "operator.op");
        assert_eq!(sent["params"], data["revokes"][index]["request"]);
    }
    for report in list(&data["removing"]) {
        assert!(report.revoke_request().is_none());
    }
    let mut duplicate = original.clone();
    let rows = duplicate["result"]["shown_grants"].as_array_mut().unwrap();
    let mut other = rows[0].clone();
    other["name"] = json!("other");
    rows.push(other);
    assert_eq!(list(&duplicate), reports[1..]);
}

#[test]
fn reported_secrets_replay_the_record_statuses_and_delivery_acknowledgements() {
    use alfonso_wire::wire::secrets::GrantState;
    use alfonso_wire::wire::setting_status::{RecordKey, RecordSet, TargetState};

    let records = cases();
    let machine = records["studio_roster"]["peers"][0]["machine_id"]
        .as_str()
        .unwrap();
    let acknowledged = json!({"result": {}});
    for (route, lifecycle) in [
        ("desktop", "desktop_checked_revoke"),
        ("phone", "phone_checked_revoke"),
    ] {
        let route = &records[route];
        let offers = route["offers"].as_array().unwrap();
        let statuses: Vec<_> = offers.iter().map(|offer| offer["status"].clone()).collect();
        let keys: Vec<_> = statuses
            .iter()
            .map(|status| {
                RecordKey::new(
                    status["id"].as_str().unwrap(),
                    status["digest"].as_str().unwrap(),
                )
                .unwrap()
            })
            .collect();
        let reply = serde_json::to_vec(&json!({"records": statuses})).unwrap();
        let delivered = RecordSet::new(keys.clone())
            .unwrap()
            .decode(&reply)
            .unwrap();
        let listed = decode_list(&serde_json::to_vec(&route["list"]["desktop"]).unwrap())
            .unwrap()
            .fleet
            .unwrap()
            .reported;
        let cancels = records[lifecycle]["cancellations"].as_array().unwrap();
        assert_eq!(keys.len(), 3);
        assert_eq!(listed.len(), keys.len());
        assert_eq!(cancels.len(), keys.len());
        for (i, key) in keys.iter().enumerate() {
            assert_eq!(offers[i]["reply"], acknowledged);
            let state = &delivered.record(key).unwrap().targets[machine].state;
            let expected = if i == 1 {
                TargetState::AppliedOverridden
            } else {
                TargetState::Applied
            };
            assert_eq!(*state, expected);
            let report = listed
                .iter()
                .find(|r| r.grant.grant_id == key.id())
                .unwrap();
            assert_eq!(report.grant.state, GrantState::Live);
            assert_eq!(report.grant.record_digest.as_deref(), Some(key.digest()));
            assert_eq!(
                cancels[i]["record_fields"]["cancels"][0]["grant_id"],
                key.id()
            );
            assert_eq!(cancels[i]["delivery_reply"], acknowledged);
        }
    }
    let ordinary = &records["ordinary_delivery"];
    for route in ["offer", "ordinary_delivery"] {
        assert_eq!(ordinary[route]["reply"], acknowledged);
    }
}

#[test]
fn reported_refusal_needs_the_vaults_exact_check_not_a_transient_class() {
    use alfonso_wire::wire::secrets::{ReportRemoval, decode_report_revoke};
    let read = |reply: &Value| decode_report_revoke(&serde_json::to_vec(reply).unwrap());
    let records = cases();
    let d = &records["desktop"];
    let refusal = &d["transient"]["desktop_reply"];
    for (reply, result) in [
        (refusal, ReportRemoval::Unavailable),
        (&d["stale_target"]["reply"], ReportRemoval::NotFound),
        (&d["revokes"][0]["reply"], ReportRemoval::Started),
    ] {
        assert_eq!(read(reply), Ok(result));
        assert_eq!(read(&reply["result"]), Ok(result));
        for started in ["yes", "unknown"] {
            let mut mixed = reply.clone();
            mixed["result"]["started"] = json!(started);
            assert!(read(&mixed).is_err());
            let mut mixed = reply.clone();
            mixed["started"] = json!(started);
            assert!(read(&mixed).is_err());
        }
    }
    for (field, value) in [
        ("class", json!("refused")),
        ("code", json!("store_error")),
        ("started", json!("yes")),
        ("started", json!("unknown")),
        ("causes", json!([{"started":"unknown"}])),
    ] {
        let mut mixed = refusal.clone();
        mixed["result"]["error"][field] = value;
        assert!(read(&mixed).is_err(), "{field}");
    }
    assert!(read(&refusal["result"]["error"]).is_err());
    for route in ["desktop", "phone"] {
        let d = &records[route];
        for revoke in d["revokes"].as_array().unwrap() {
            assert_eq!(read(&revoke["reply"]), Ok(ReportRemoval::Started));
        }
        for case in ["plain", "stale_target"] {
            assert_eq!(read(&d[case]["reply"]), Ok(ReportRemoval::NotFound));
        }
        assert_eq!(
            read(&d["transient"]["desktop_reply"]),
            Ok(ReportRemoval::Unavailable)
        );
        assert!(read(&d["transient"]["phone_reply"]).is_err());
        assert!(read(&d["transient"]["admin_error"]).is_err());
    }
}

#[test]
fn reported_secrets_only_count_when_complete_and_in_fleet_mode() {
    let mut reply = cases()["desktop"]["list"]["desktop"].clone();
    let read = |r: &Value| decode_list(&serde_json::to_vec(r).unwrap()).unwrap().fleet;
    for (path, value) in [
        ("/computer", json!("Studio")),
        ("/grant/grant_id", json!("secret")),
        ("/grant/record_digest", json!("A".repeat(64))),
        ("/grant/state", json!("held")),
        ("/grant/state", json!("unconfirmed")),
        ("/can_revoke", Value::Null),
    ] {
        let mut bad = reply.clone();
        *bad["result"]["shown_grants"][0].pointer_mut(path).unwrap() = value;
        let kept = read(&bad).unwrap().reported;
        assert_eq!(kept.len(), 2, "{path}");
        assert!(kept[1].grant.sign_in);
    }
    reply["result"].as_object_mut().unwrap().remove("mode");
    assert!(read(&reply).is_none());
}

#[test]
fn reported_waiting_rows_survive_an_absent_or_unreadable_date() {
    let mut list = cases()["desktop"]["removing"].clone();
    let grants = list["result"]["shown_grants"].as_array_mut().unwrap();
    grants[0]["grant"]
        .as_object_mut()
        .unwrap()
        .remove("removing_since_ms");
    grants[1]["grant"]["removing_since_ms"] = json!("not a date");
    let decoded = decode_list(&serde_json::to_vec(&list).unwrap()).unwrap();
    let fleet = decoded.fleet.unwrap();
    assert_eq!(fleet.reported.len(), 3);
    for report in &fleet.reported[..2] {
        assert!(report.grant.removing);
        assert_eq!(report.removing_since_ms, None);
        assert!(report.revoke_request().is_none());
    }
}
