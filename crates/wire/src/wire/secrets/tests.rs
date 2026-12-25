use super::*;
use crate::wire::vault_approval::naming;

fn sample(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap()
}

fn bytes(file: &Value) -> Vec<u8> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let bytes = URL_SAFE_NO_PAD
        .decode(file["reply_b64url"].as_str().unwrap())
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        file["reply"]
    );
    bytes
}

#[test]
fn secrets_explicit_fleet_home_rejects_mixed_refusals() {
    let member = "fed-computer:00000000000000000000000000000011";
    let refusal = json!({"code": "secret_home_elsewhere", "remedy_member": member});
    for mut body in [refusal.clone(), json!({"error": refusal})] {
        let expected = Err(Failure::Refused {
            code: "secret_home_elsewhere".into(),
            remedy_member: Some(member.into()),
            key_unusable: None,
        });
        assert_eq!(decode_home(body.to_string().as_bytes()), expected);
        assert_eq!(
            decode_home(json!({"result": body}).to_string().as_bytes()),
            expected
        );

        body["mode"] = json!("fleet");
        body["home"] = json!(true);
        body["home_member_id"] = Value::Null;
        assert_eq!(
            decode_home(body.to_string().as_bytes()),
            Err(Failure::Unreadable)
        );
        assert_eq!(
            decode_home(json!({"result": body}).to_string().as_bytes()),
            Err(Failure::Unreadable)
        );
    }
}

#[test]
fn secrets_inventory_and_put_match_desktop_recordings() {
    let list = sample(fixture!("desktop-secrets-v1/list.result.json"));
    let listing = decode_list(&bytes(&list)).unwrap();
    assert_eq!(listing.fleet, None, "a forwarded list has no fleet members");
    let rows = listing.secrets.clone();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].kind, Kind::AgentApiKey);
    assert_eq!(rows[0].grants[0].agent_id.as_deref(), Some("desktop-agent"));
    assert_eq!(rows[1].origin.as_deref(), Some("https://x.test"));
    assert_eq!(
        decode_list(&serde_json::to_vec(&list["reply"]["result"]).unwrap()),
        Ok(listing)
    );
    let put = sample(fixture!("desktop-secrets-v1/put.stored.json"));
    let spec = Put {
        name: "desktop-key".into(),
        scope: PutScope::AgentApiKey {
            rules: vec![HostRule {
                host: "x.test".into(),
                path_prefix: None,
                port: None,
            }],
            location: "authorization_bearer".into(),
        },
    };
    let (target, _, body) = spec.request(PutValues::new(
        "fixture-only".into(),
        String::new(),
        String::new(),
    ));
    assert_eq!(target, Op::VaultOperator.target());
    assert_eq!(
        serde_json::from_slice::<Value>(body.as_ref()).unwrap(),
        put["request"]
    );
    assert_eq!(format!("{body:?}"), "PutBody([redacted])");
    assert_eq!(decode_put(&bytes(&put)), Ok(()));
    let revoke = sample(fixture!("desktop-secrets-v1/revoke.result.json"));
    let (_, _, body) = revoke_request("01HF7YAT000000000000000001");
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        revoke["request"]
    );
    assert_eq!(decode_revoke(&bytes(&revoke)), Ok(Revoked::Now));
}

const NOW: i64 = 1_700_000_000_000;

#[test]
fn secrets_delete_checks_the_statement_and_sends_only_the_unsigned_envelope() {
    let rows = decode_list(&bytes(&sample(fixture!(
        "desktop-secrets-v1/list.result.json"
    ))))
    .unwrap()
    .secrets;
    let preview = sample(fixture!("desktop-secrets-v1/delete.statement.json"));
    let (_, _, body) = delete_preview(&rows[0].name);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        preview["request"]
    );
    let check = decode_home(&bytes(&sample(fixture!(
        "secret-home-desktop-v1/home.confirm.json"
    ))))
    .unwrap();
    let statement = DeleteStatement::decode(&bytes(&preview), &rows[0], &check).unwrap();
    let commit = statement.commit(NOW, check.authority()).unwrap();
    // The vault recorded this commit when it still took one from this app
    // without asking anyone, under a fingerprint of zeros. The rest of its
    // bytes are this app's.
    let earlier = sample(fixture!(
        "desktop-secrets-v1/delete.commit.development.json"
    ));
    let ours = commit.params["envelope_b64url"].as_str().unwrap();
    assert_eq!(
        json!({"envelope_b64url": naming(ours, "00000000000000000000000000000000")}),
        earlier["request"]["params"]
    );
    let confirmed = sample(fixture!("desktop-confirm-v1/delete.confirmed.json"));
    assert_eq!(commit.params.as_object().unwrap().len(), 1);
    assert!(commit.params.get("signature_b64url").is_none());
    assert_eq!(decode_delete(&commit, &bytes(&confirmed)), Ok(()));
    assert_eq!(
        decode_delete(
            &commit,
            br#"{"results":[{"outcome":"granted","request_id":"wrong"}]}"#
        ),
        Err(Failure::Unreadable)
    );
    assert!(statement.commit(NOW + 600_000, check.authority()).is_err());
    // Any other home, that earlier vault's own among them, commits nothing.
    for home in [
        fixture!("secret-home-desktop-v1/home.development.json"),
        fixture!("secret-home-desktop-v1/home.off.json"),
        fixture!("secret-home-desktop-v1/home.unset.single.json"),
    ] {
        let home = decode_home(&bytes(&sample(home))).unwrap();
        assert!(!home.authority().confirms());
        assert!(statement.commit(NOW, home.authority()).is_err(), "{home:?}");
    }
    assert!(DeleteStatement::decode(&bytes(&preview), &rows[1], &check).is_err());
    let mut replaced = rows[0].clone();
    replaced.incarnation = "00000000000000000000000000000001".into();
    assert!(DeleteStatement::decode(&bytes(&preview), &replaced, &check).is_err());
}

/// `reply`, a recorded `secret.delete` statement reply, carrying
/// `statement` instead of the one it was recorded with.
fn with_statement(reply: &Value, statement: &Value) -> Vec<u8> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let mut reply = reply.clone();
    reply["result"]["statement_b64url"] = URL_SAFE_NO_PAD
        .encode(serde_json::to_vec(statement).unwrap())
        .into();
    serde_json::to_vec(&reply).unwrap()
}

/// `row` as a synced secret whose list names `items` as its values.
fn listed_with(row: &Entry, items: &Value) -> Entry {
    let mut entry = row.clone();
    entry.sync = Some(
        serde_json::from_value(
            json!({"items": items.as_array().unwrap().iter().map(|item| {
            let mut item = item.clone();
            item["owner"] = json!("a".repeat(32));
            item["created_at_ms"] = json!(NOW);
            item
        }).collect::<Vec<_>>()}),
        )
        .unwrap(),
    );
    entry
}

/// The recorded v1 statement reply for `desktop-key`, and a tag's
/// `phone.json` `v2_statement` with that reply's request, computer and
/// secret identity, so it can be checked against the recorded home.
fn v2_statement(phone: &str) -> (Value, Value) {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let preview = sample(fixture!("desktop-secrets-v1/delete.statement.json"));
    let reply: Value = serde_json::from_slice(&bytes(&preview)).unwrap();
    let v1: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(reply["result"]["statement_b64url"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    let phone: Value = serde_json::from_str(phone).unwrap();
    let mut v2 = phone["v2_statement"].clone();
    assert_eq!(v2["v"], "ck-secret-delete-statement/v2");
    for field in ["request_id", "member_id", "secret", "request_expires_at_ms"] {
        v2[field] = v1[field].clone();
    }
    (reply, v2)
}

/// A synced secret's delete statement (v2) names the values it deletes,
/// and the one the person approves must name exactly the set the list
/// showed. The statement's own fields here are `sync-change-sets-v1`'s
/// `phone.json` `v2_statement`, which the commit carries signed as its
/// `statement_b64url`; its request, computer and secret identity are the
/// v1 preview's, so the one recording can be checked against this home.
#[test]
fn a_synced_secrets_delete_statement_must_name_the_listed_set() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

    let rows = decode_list(&bytes(&sample(fixture!(
        "desktop-secrets-v1/list.result.json"
    ))))
    .unwrap()
    .secrets;
    let home = decode_home(&bytes(&sample(fixture!(
        "secret-home-desktop-v1/home.confirm.json"
    ))))
    .unwrap();
    let (reply, v2) = v2_statement(fixture!("sync-change-sets-v1/phone.json"));
    let v1: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(reply["result"]["statement_b64url"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    let phone: Value = serde_json::from_str(fixture!("sync-change-sets-v1/phone.json")).unwrap();
    let with = |statement: &Value| with_statement(&reply, statement);
    let listed = |items: Value| listed_with(&rows[0], &items);
    let set = phone["v2_statement"]["items"].clone();
    // The listed set: the statement is approved as the vault sent it.
    let statement = DeleteStatement::decode(&with(&v2), &listed(set.clone()), &home).unwrap();
    assert!(statement.commit(NOW, home.authority()).is_ok());
    // A value since edited in place, or another value added: the set the
    // vault would delete is not the one the person saw.
    let raised = json!([{"item_id": set[0]["item_id"], "version": 2}]);
    let added = json!([set[0], {"item_id": "5".repeat(32), "version": 1}]);
    for other in [raised, added] {
        assert_eq!(
            DeleteStatement::decode(&with(&v2), &listed(other), &home),
            Err(Failure::SetChanged)
        );
    }
    // A secret kept on this computer alone takes a v1 statement only, and
    // a synced one a v2.
    assert_eq!(
        DeleteStatement::decode(&with(&v2), &rows[0], &home),
        Err(Failure::SetChanged)
    );
    assert_eq!(
        DeleteStatement::decode(&with(&v1), &listed(set), &home),
        Err(Failure::Unreadable)
    );
    // The batch the phone signed before the vault's change is refused.
    assert_eq!(
        result(&serde_json::to_vec(&phone["presigned_v1_mixed_batch"]["response"]).unwrap())
            .unwrap_err()
            .code(),
        Some("not_found")
    );
}

const FLEET_PAGE_CASES: &str = fixture!("secrets-page-fleet-v1/cases.json");

fn fleet_page_reply(case: &str) -> Value {
    let cases: Value = serde_json::from_str(FLEET_PAGE_CASES).unwrap();
    cases[case]["desktop"]["reply"].clone()
}

fn decode_captured(reply: &Value) -> (Listing, Vec<String>) {
    let body = serde_json::to_vec(reply).unwrap();
    let mut listing = None;
    let lines = crate::log::capture(|| {
        listing = Some(decode_list(&body).unwrap());
    });
    (listing.unwrap(), lines)
}

fn first_copy_grant(listing: &Listing) -> &FleetGrant {
    &listing
        .fleet
        .as_ref()
        .unwrap()
        .other_computers
        .as_ref()
        .unwrap()[0]
        .secrets[0]
        .fleet_grants[0]
}

#[test]
fn a_copy_with_removing_true_reads_it_beside_its_reported_state() {
    let cases: Value = serde_json::from_str(FLEET_PAGE_CASES).unwrap();
    let mut decoded = None;
    let mut phone_decoded = None;
    let mut unmarked = None;
    let lines = crate::log::capture(|| {
        for route in ["desktop", "phone"] {
            let wrapped = cases["copy_removal_pending"][route]["reply"].clone();
            let bare = wrapped["result"].clone();
            let listing = decode_list(&serde_json::to_vec(&wrapped).unwrap()).unwrap();
            let bare_listing = decode_list(&serde_json::to_vec(&bare).unwrap()).unwrap();
            assert_eq!(
                listing, bare_listing,
                "{route}: wrapped and bare read alike"
            );
            if route == "desktop" {
                decoded = Some(listing);
            } else {
                phone_decoded = Some(listing);
            }
        }
        unmarked =
            decode_list(&serde_json::to_vec(&cases["copy_live"]["desktop"]["reply"]).unwrap()).ok();
    });
    assert!(lines.is_empty(), "valid replies log nothing: {lines:?}");

    let listing = decoded.unwrap();
    assert_eq!(
        Some(listing.clone()),
        phone_decoded,
        "both routes read alike"
    );
    let grant = first_copy_grant(&listing);
    assert!(grant.removing);
    assert_eq!(grant.state, GrantState::Live);
    assert!(
        listing.secrets.iter().all(|entry| entry
            .fleet_grants
            .iter()
            .flatten()
            .all(|own| !own.removing)),
        "the member is only on the copy's grant"
    );
    assert!(!first_copy_grant(&unmarked.unwrap()).removing);
}

#[test]
fn removing_true_is_read_on_held_and_unconfirmed_copies_and_logged_nowhere() {
    for (wire_state, expected) in [
        ("live", GrantState::Live),
        ("held", GrantState::Held),
        ("unconfirmed", GrantState::Unconfirmed),
    ] {
        let mut reply = fleet_page_reply("copy_removal_pending");
        reply["result"]["other_computers"][0]["secrets"][0]["fleet_grants"][0]["state"] =
            json!(wire_state);
        let (listing, lines) = decode_captured(&reply);
        assert!(lines.is_empty(), "{wire_state}: {lines:?}");
        let grant = first_copy_grant(&listing);
        assert!(grant.removing, "{wire_state}");
        assert_eq!(grant.state, expected);
    }
}

#[test]
fn removing_with_another_value_is_missing_with_a_log_line_and_keeps_the_grant() {
    for bad in [
        Value::Bool(false),
        json!("true"),
        json!(1),
        Value::Null,
        json!(["true"]),
        json!({"value": true}),
    ] {
        let mut reply = fleet_page_reply("copy_removal_pending");
        let grant_json =
            &mut reply["result"]["other_computers"][0]["secrets"][0]["fleet_grants"][0];
        let id = grant_json["grant_id"].as_str().unwrap().to_owned();
        grant_json["removing"] = bad.clone();
        let (listing, lines) = decode_captured(&reply);
        let grant = first_copy_grant(&listing);
        assert!(!grant.removing, "{bad}: removing is read as missing");
        assert_eq!(grant.state, GrantState::Live);
        assert_eq!(lines.len(), 1, "{bad}: one log line, got {lines:?}");
        assert!(
            lines[0].contains("removing") && lines[0].contains(&id),
            "{bad}: {lines:?}"
        );
    }
}

#[test]
fn removing_on_own_grants_or_a_removed_copy_is_missing_with_a_log_line() {
    let mut own = fleet_page_reply("fleet_own_grants");
    let own_id = own["result"]["secrets"][0]["fleet_grants"][0]["grant_id"]
        .as_str()
        .unwrap()
        .to_owned();
    own["result"]["secrets"][0]["fleet_grants"][0]["removing"] = Value::Bool(true);
    let (listing, lines) = decode_captured(&own);
    let own_grants = listing.secrets[0].fleet_grants.as_ref().unwrap();
    assert_eq!(own_grants.len(), 6, "the own grant stays listed");
    assert!(own_grants.iter().all(|grant| !grant.removing));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("removing") && lines[0].contains(&own_id));

    let mut ssh = fleet_page_reply("fleet_own_grants");
    let ssh_id = ssh["result"]["ssh_keys"][0]["fleet_grants"][0]["grant_id"]
        .as_str()
        .unwrap()
        .to_owned();
    ssh["result"]["ssh_keys"][0]["fleet_grants"][0]["removing"] = Value::Bool(true);
    let (listing, lines) = decode_captured(&ssh);
    let fleet = listing.fleet.unwrap();
    let ssh_grants = fleet.ssh_keys.as_ref().unwrap()[0]
        .fleet_grants
        .as_ref()
        .unwrap();
    assert_eq!(ssh_grants.len(), 1, "the SSH-key grant stays listed");
    assert!(!ssh_grants[0].removing);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("removing") && lines[0].contains(&ssh_id));

    let mut removed = fleet_page_reply("copy_removed");
    removed["result"]["other_computers"][0]["secrets"][0]["fleet_grants"][0]["removing"] =
        Value::Bool(true);
    let (listing, lines) = decode_captured(&removed);
    let grant = first_copy_grant(&listing);
    assert_eq!(grant.state, GrantState::Removed);
    assert!(!grant.removing, "removing is gone once state is removed");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("removing") && lines[0].contains(&grant.grant_id));
}

#[test]
fn bad_removing_members_dont_touch_a_valid_neighbour_in_the_same_reply() {
    let mut reply = fleet_page_reply("copy_removal_pending");
    let mut bad_value =
        reply["result"]["other_computers"][0]["secrets"][0]["fleet_grants"][0].clone();
    bad_value["grant_id"] = json!("0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d");
    bad_value["removing"] = json!("yes");
    reply["result"]["other_computers"][0]["secrets"][0]["fleet_grants"]
        .as_array_mut()
        .unwrap()
        .push(bad_value);
    // Give this computer one real own grant carrying an invalid `removing`.
    let own =
        fleet_page_reply("fleet_own_grants")["result"]["secrets"][0]["fleet_grants"][0].clone();
    let mut own_bad = own;
    own_bad["removing"] = Value::Bool(true);
    reply["result"]["secrets"][0]["fleet_grants"] = json!([own_bad]);

    let (listing, lines) = decode_captured(&reply);
    let copies = &listing.fleet.unwrap().other_computers.unwrap()[0].secrets[0].fleet_grants;
    assert_eq!(copies.len(), 2);
    assert!(
        copies[0].removing,
        "the valid neighbour still reads removing"
    );
    assert!(!copies[1].removing);
    assert!(!listing.secrets[0].fleet_grants.as_ref().unwrap()[0].removing);
    assert_eq!(lines.len(), 2, "one line per bad member only: {lines:?}");
}

/// A listed key keeps the port of its rule, in the simple form and in a
/// list, and a port no vault writes leaves the list unreadable rather than
/// showing the key without it.
#[test]
fn listed_keys_keep_their_ports_and_a_wrong_one_is_unreadable() {
    let listing = |scope: Value| {
        let mut entry = serde_json::json!({
            "name": "nas", "kind": "agent_api_key", "state": "active",
            "incarnation": "0123456789abcdef0123456789abcdef",
            "location": "authorization_bearer", "grants": [], "flow_grants": [],
        });
        entry
            .as_object_mut()
            .unwrap()
            .extend(scope.as_object().unwrap().clone());
        decode_list(&serde_json::to_vec(&serde_json::json!({"secrets": [entry]})).unwrap())
    };
    let texts = |scope| -> Vec<String> {
        let listing = listing(scope).unwrap();
        let rules = listing.secrets[0].key_rules();
        rules.iter().map(HostRule::text).collect()
    };
    let flat = |port: Value| serde_json::json!({"host": "nas.home.example", "path_prefix": "/v1", "port": port});
    assert_eq!(texts(flat(8443.into())), ["nas.home.example:8443/v1"]);
    assert_eq!(
        texts(serde_json::json!({"rules": [
            {"host": "2001:db8::1", "path_prefix": "", "port": 80},
            {"host": "2001:db8::1", "path_prefix": ""},
        ]})),
        ["[2001:db8::1]:80", "[2001:db8::1]"]
    );
    for port in [
        Value::Null,
        0.into(),
        443.into(),
        65_536.into(),
        "8443".into(),
    ] {
        assert_eq!(listing(flat(port.clone())), Err(Failure::Unreadable));
        assert_eq!(
            listing(serde_json::json!({"rules": [flat(port)]})),
            Err(Failure::Unreadable)
        );
    }
}

/// A store request names the port, and so does the operation the person's
/// press of Store authorises. Without one there is no such member.
#[test]
fn a_store_names_the_port_only_when_there_is_one() {
    let scope = |port| {
        let put = Put {
            name: "nas".into(),
            scope: PutScope::AgentApiKey {
                rules: vec![HostRule {
                    host: "nas.home.example".into(),
                    path_prefix: Some("/v1".into()),
                    port,
                }],
                location: "authorization_bearer".into(),
            },
        };
        put.choice()
    };
    assert_eq!(
        scope(None),
        r#"{"kind":"agent_api_key","host":"nas.home.example","path_prefix":"/v1","location":"authorization_bearer"}"#
    );
    assert_eq!(
        scope(Port::new(8443)),
        r#"{"kind":"agent_api_key","rules":[{"host":"nas.home.example","path_prefix":"/v1","port":8443}],"location":"authorization_bearer"}"#
    );
}

/// The vault's recorded lists of keys for a port or an IP address: each rule
/// with its port, whether another such key would be taken now, and the two
/// ways such a key can be saved and still not be of use everywhere.
#[test]
fn recorded_lists_of_keys_for_ports_and_addresses_read_whole() {
    let cases = sample(fixture!("secret-rule-port-vault-v1-pretag/list.json"));
    let cases = cases.as_array().unwrap();
    let list = |at: usize, name: &str| {
        assert_eq!(cases[at]["case"], name);
        let reply = &cases[at]["reply"];
        let listing = decode_list(&serde_json::to_vec(reply).unwrap()).unwrap();
        let wrapped = serde_json::to_vec(&json!({"result": reply})).unwrap();
        assert_eq!(decode_list(&wrapped).as_ref(), Ok(&listing));
        listing
    };
    let every = list(0, "every-form");
    assert!(every.rule_ports);
    let rules: Vec<(&str, Vec<String>)> = every
        .secrets
        .iter()
        .map(|row| {
            assert!(row.waiting_computers.is_empty() && row.unusable_reason.is_none());
            let rules = row.key_rules();
            (&*row.name, rules.iter().map(HostRule::text).collect())
        })
        .collect();
    let owned =
        |rules: &[&str]| -> Vec<String> { rules.iter().map(|&rule| rule.to_owned()).collect() };
    assert_eq!(
        rules,
        [
            ("ipv4", owned(&["192.0.2.10"])),
            ("ipv6-and-port", owned(&["[2001:db8::1]:8443/v1"])),
            (
                "mixed",
                owned(&[
                    "192.0.2.10",
                    "[2001:db8::1]:8443/v1",
                    "api.example/v1",
                    "nas.home.example:80",
                    "nas.home.example",
                    "nas.home.example:8443",
                ])
            ),
            ("name-and-port", owned(&["nas.home.example:8443"])),
        ]
    );
    let refusing = list(1, "a-port-would-be-refused-now");
    assert!(!refusing.rule_ports && refusing.secrets.is_empty());
    let waiting = list(2, "not-on-another-computer-yet");
    assert_eq!(
        waiting.secrets[0].waiting_computers,
        ["fed-computer:33333333333333333333333333333333"]
    );
    let refused = &list(3, "an-address-refused-now").secrets[0];
    assert_eq!(refused.state, SecretState::Corrupt);
    assert_eq!(refused.unusable_reason, Some(Unusable::AddressRefused));
    assert_eq!(cases.len(), 4);

    // A reason a newer vault adds costs nothing but its words, and only a
    // plain yes says that ports are taken.
    let mut newer = cases[3]["reply"].clone();
    newer["secrets"][0]["unusable_reason"] = json!("something_new");
    newer["rule_ports"] = json!("yes");
    let newer = decode_list(&serde_json::to_vec(&newer).unwrap()).unwrap();
    assert_eq!(newer.secrets[0].unusable_reason, Some(Unusable::Unknown));
    assert!(!newer.rule_ports);
}

/// What the app asks the vault to store is what the vault recorded taking,
/// member for member, except that a member with nothing in it is left out.
/// A phone's deposit is another request with the same rules, and shows that
/// the vault refuses a port beside `host`.
#[test]
fn a_key_for_a_port_or_an_address_is_stored_as_recorded() {
    let puts = sample(fixture!("secret-rule-port-vault-v1-pretag/put.json"));
    let puts = puts.as_array().unwrap();
    assert_eq!(puts.len(), 5);
    let rule = |rule: &Value| -> HostRule { serde_json::from_value(rule.clone()).unwrap() };
    for recorded in puts {
        let mut body = recorded["op_body"].clone();
        body.as_object_mut()
            .unwrap()
            .retain(|_, value| !value.is_null());
        let rules = match body.get("rules") {
            Some(rules) => rules.as_array().unwrap().iter().map(rule).collect(),
            None => vec![rule(&json!({"host": body["host"]}))],
        };
        let put = Put {
            name: body["name"].as_str().unwrap().into(),
            scope: PutScope::AgentApiKey {
                rules,
                location: body["location"].as_str().unwrap().into(),
            },
        };
        let values = PutValues::new(
            "example-service-key-0001".into(),
            String::new(),
            String::new(),
        );
        let (_, _, sent) = put.request(values);
        let sent: Value = serde_json::from_slice(sent.as_ref()).unwrap();
        assert_eq!(sent["params"], body, "{}", recorded["case"]);

        let reply = decode_put(&serde_json::to_vec(&recorded["reply"]).unwrap());
        if recorded["case"] == "old-approvals" {
            let refused = reply.unwrap_err();
            assert_eq!(refused.code(), Some("secret_port_unsupported"));
        } else {
            assert_eq!(reply, Ok(()));
        }
    }

    let deposits = sample(fixture!("secret-rule-port-vault-v1-pretag/deposit.json"));
    let deposits = deposits["cases"].as_array().unwrap();
    for (deposit, put) in deposits.iter().zip(&puts[..4]) {
        let (theirs, ours) = (&deposit["request"]["params"], &put["op_body"]);
        for member in ["host", "rules"] {
            assert_eq!(theirs[member], ours[member], "{}", deposit["case"]);
        }
    }
    let beside = deposits.last().unwrap();
    assert_eq!(beside["case"], "a-port-beside-host");
    assert_eq!(beside["reply"]["error"], "invalid_params");
}

/// A Fonso's request for such a key names its rule as this app writes it, and
/// the statement is one this app can check.
#[test]
fn recorded_uses_name_the_rule_this_app_writes() {
    let uses = sample(fixture!("secret-rule-port-vault-v1-pretag/use.json"));
    let texts: Vec<String> = uses
        .as_array()
        .unwrap()
        .iter()
        .take(3)
        .map(|case| {
            let rule = super::super::secret_rule::Rule::read(&case["statement"]["use"]).unwrap();
            assert_eq!(rule.check_signed("authorization_bearer"), Ok(()));
            rule.text()
        })
        .collect();
    assert_eq!(
        texts,
        [
            "nas.home.example:8443",
            "192.0.2.10",
            "[2001:db8::1]:8443/v1"
        ]
    );
}

/// Replays the vault's recorded `secret-key-unusable-v1` set (handed over on
/// 24 December 2026 before its tag, pinned under
/// `secret-key-unusable-v1`): the three refusals of a new service key
/// and the corrected key's success. `operator.op` answers refusals in a
/// Response frame's `result.error`; the same recorded `error` also reads when
/// wrapped only in `{"error": …}` or sent bare.
#[test]
fn secret_key_unusable_recorded_bodies_decode_their_reason_and_min_length() {
    for (file, expected) in [
        (
            fixture!("secret-key-unusable-v1/operator.too_short.json"),
            Some(KeyUnusable::TooShort { min_length: 16 }),
        ),
        (
            fixture!("secret-key-unusable-v1/operator.placeholder_text.json"),
            Some(KeyUnusable::PlaceholderText),
        ),
        (
            fixture!("secret-key-unusable-v1/operator.unsendable_character.json"),
            Some(KeyUnusable::UnsendableCharacter),
        ),
    ] {
        let raw = sample(file);
        let recorded = bytes(&raw);
        for body in [
            recorded.clone(),
            serde_json::to_vec(&raw["reply"]["result"]).unwrap(),
            serde_json::to_vec(&raw["reply"]["result"]["error"]).unwrap(),
        ] {
            let error = decode_put(&body).unwrap_err();
            assert_eq!(error.code(), Some("secret_key_unusable"));
            assert_eq!(error.key_unusable(), expected);
        }
    }

    let stored = sample(fixture!("secret-key-unusable-v1/operator.stored.json"));
    assert_eq!(decode_put(&bytes(&stored)), Ok(()));

    // A reason (or `min_length`) the app can't word keeps `code` and leaves
    // `key_unusable` None so the page says its general unusable-key sentence.
    let too_short = sample(fixture!("secret-key-unusable-v1/operator.too_short.json"));
    for changed in [
        serde_json::json!({"reason": "a_later_reason"}),
        serde_json::json!({"reason": Value::Null}),
        serde_json::json!({"min_length": Value::Null}),
        serde_json::json!({"min_length": 0}),
        serde_json::json!({"min_length": "16"}),
    ] {
        let mut reply = too_short["reply"].clone();
        for (key, value) in changed.as_object().unwrap() {
            reply["result"]["error"][key] = value.clone();
        }
        let error = decode_put(&serde_json::to_vec(&reply).unwrap()).unwrap_err();
        assert_eq!(error.code(), Some("secret_key_unusable"));
        assert_eq!(error.key_unusable(), None);
    }

    // Another code carrying a `reason` member never reads as an unusable key.
    let mut other = too_short["reply"].clone();
    other["result"]["error"]["code"] = json!("name_exists");
    let error = decode_put(&serde_json::to_vec(&other).unwrap()).unwrap_err();
    assert_eq!(error.code(), Some("name_exists"));
    assert_eq!(error.key_unusable(), None);
}
