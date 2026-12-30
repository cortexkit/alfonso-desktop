use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;

fn set(name: &str) -> Value {
    let text = match name {
        "list" => fixture!("plugin-access-v1.8/list.json"),
        "multiple" => fixture!("plugin-access-v1.8/list-two-grants.json"),
        "partial" => fixture!("plugin-access-v1.8/list-partial-grant.json"),
        "removal" => fixture!("plugin-access-v1.8/revoke-confirmation-refusals.json"),
        "switch" => fixture!("plugin-access-v1.8/switch.json"),
        "admission" => fixture!("plugin-access-v1.8/switch-admission.json"),
        "confirmation" => fixture!("plugin-access-v1.8/switch-confirmation-refusals.json"),
        "install" => fixture!("plugin-access-v1.8/switch-install-refusals.json"),
        "commit" => fixture!("plugin-access-v1.8/switch-revoke-commit-failure.json"),
        other => panic!("no sample set {other}"),
    };
    serde_json::from_str(text).expect("a pinned sample set")
}

/// A reply recorded in `fixtures/plugin-access-v1.8`, as Service Connections
/// sends it: the body of a plain response frame, refusals included.
fn body(set_name: &str, case: &str) -> Vec<u8> {
    let reply = set(set_name)[case].clone();
    assert!(!reply.is_null(), "{set_name} has {case}");
    reply.to_string().into_bytes()
}

fn access(package: &str, state: State) -> Access {
    Access {
        package: package.into(),
        state,
        shared: false,
        title: None,
        record: None,
    }
}

#[test]
fn both_alfonsos_have_access_while_the_added_server_still_needs_sign_in() {
    let example: Value =
        serde_json::from_str(fixture!("connections-app-v1.17/mcp-add-two-picks.json"))
            .expect("the recorded Add and two subsequent reads");
    let agents = ["two-picks-ada", "two-picks-bo"];
    assert_eq!(example["request"]["params"]["picks"], json!(agents));
    assert_eq!(example["reply"]["body"]["state"], "auth_required");
    let mut permissions = std::collections::BTreeSet::new();
    for agent in agents {
        let listed_for = &example["lists"][agent];
        assert_eq!(
            serde_json::from_slice::<Value>(&list(agent).body()).unwrap(),
            listed_for["request"]
        );
        let reply = &listed_for["reply"]["body"];
        let rows = list_reply(Ok(serde_json::to_vec(reply).unwrap())).unwrap();
        let team_docs = Access {
            title: Some("Team docs".into()),
            ..access("@local/plugin-teamdocs", State::Granted)
        };
        assert_eq!(rows, [team_docs]);
        let id = reply["result"]["plugins"][0]["permission_id"]
            .as_str()
            .unwrap();
        assert!(!id.is_empty() && permissions.insert(id));
    }
}

#[test]
fn the_calls_name_only_what_service_connections_admits() {
    let agent = "agent_0000000000000001";
    let notion = "@cortexkit/plugin-notion";
    assert_eq!(list(agent).params(), &json!({"agent_id": agent}));
    for (request, op, name) in [
        (
            grant(agent, notion, None),
            Op::PluginAccessGrant,
            "plugin_access.grant",
        ),
        (
            revoke(agent, notion),
            Op::PluginAccessRevoke,
            "plugin_access.revoke",
        ),
    ] {
        assert_eq!(request.op(), op);
        assert_eq!(
            request.params(),
            &json!({"agent_id": agent, "package": notion})
        );
        let sent: Value = serde_json::from_slice(&request.body()).unwrap();
        assert_eq!(sent["method"], name);
        assert_eq!(op.module(), "plexus");
    }
    assert_eq!(Op::PluginAccessList.name(), "plugin_access.list");
}

#[test]
fn both_plugin_switches_allow_time_for_the_computer_check_but_listing_does_not() {
    let agent = "agent_0000000000000001";
    let notion = "@cortexkit/plugin-notion";
    for request in [grant(agent, notion, None), revoke(agent, notion)] {
        assert_eq!(
            request.options().timeout,
            std::time::Duration::from_secs(300),
            "{:?}",
            request.op()
        );
    }
    assert_eq!(
        list(agent).options().timeout,
        crate::wire::call_options().timeout
    );
}

#[test]
fn a_plugin_removal_that_was_not_confirmed_does_not_report_off() {
    for (case, expected) in [
        ("operator_declined", Refusal::Declined),
        ("operator_presence_unavailable", Refusal::CheckIncomplete),
        ("route_closed", Refusal::CheckIncomplete),
    ] {
        let frame: ErrorBody =
            serde_json::from_value(set("confirmation")[case]["error"].clone()).unwrap();
        for reply in [
            Ok(body("confirmation", case)),
            Err(CallError::Module(frame)),
        ] {
            assert_eq!(
                switch_reply(Op::PluginAccessRevoke, reply),
                Err(expected.clone()),
                "{case}"
            );
        }
    }
}

#[test]
fn the_list_reads_each_installed_plugin_and_its_state() {
    assert_eq!(listed(&body("list", "empty")), Ok(vec![]));
    let two = vec![
        access("@cortexkit/plugin-drive", State::None),
        access("@cortexkit/plugin-notion", State::Granted),
    ];
    assert_eq!(listed(&body("list", "granted")), Ok(two.clone()));
    // The management surface wraps a reply in `result`; a bare one reads
    // the same.
    let bare = set("list")["granted"]["result"].to_string();
    assert_eq!(listed(bare.as_bytes()), Ok(two));
}

/// An answer without the list says nothing about what is installed: it is
/// a failed read, never an empty list.
#[test]
fn a_list_without_plugins_is_no_list() {
    assert!(listed(br#"{"result":{}}"#).is_err());
    assert!(listed(b"not json").is_err());
    // A row without its state still shows its plugin, as a state this app
    // doesn't know.
    assert_eq!(
        listed(
            br#"{"result":{"plugins":[{"package":"@x/p"},{"package":"@x/q","state":"paused"}]}}"#
        ),
        Ok(vec![
            access("@x/p", State::Other),
            access("@x/q", State::Other)
        ])
    );
}

#[test]
fn a_permission_row_does_not_decide_the_plugin_switch() {
    let multiple = set("multiple");
    let permission = multiple["permission_before"]["id"].as_str().unwrap();
    let partial = set("partial");
    let before = &multiple["list_before"];
    let after = &multiple["list_after"];
    for (reply, expected) in [
        (before, State::Granted),
        (&partial, State::None),
        (after, State::None),
    ] {
        let rows = list_reply(Ok(serde_json::to_vec(reply).unwrap())).unwrap();
        assert_eq!(rows, [access("@cortexkit/plugin-notion", expected)]);
    }
    for reply in [before, &partial] {
        assert_eq!(reply["result"]["plugins"][0]["permission_id"], permission);
    }
    assert!(after["result"]["plugins"][0].get("permission_id").is_none());
    assert_eq!(multiple["permissions_after"], json!([]));
    assert_eq!(
        crate::wire::permissions::revoke_outcome(Ok(body("multiple", "permissions_revoke"))),
        crate::wire::permissions::Revoke::Revoked
    );
}

#[test]
fn removing_plugin_access_reads_the_same_confirmation_refusals_as_granting_it() {
    assert_eq!(
        fixture!("plugin-access-v1.8/revoke-confirmation-refusals.json"),
        fixture!("plugin-access-v1.8/switch-confirmation-refusals.json")
    );
    for (case, expected) in [
        ("operator_declined", Refusal::Declined),
        ("operator_presence_unavailable", Refusal::CheckIncomplete),
        ("route_closed", Refusal::CheckIncomplete),
    ] {
        assert_eq!(
            switch_reply(Op::PluginAccessRevoke, Ok(body("removal", case))),
            Err(expected),
            "{case}"
        );
    }
}

#[test]
fn a_refused_list_is_a_failed_read_in_plain_words() {
    let words = listed(&body("list", "refusal")).unwrap_err();
    assert_eq!(
        words,
        "Service Connections couldn\u{2019}t give the installed plugins."
    );
    let frame = list_reply(Err(CallError::Module(ErrorBody::new(
        "unknown_method",
        "'plugin_access.list' is not a plexus management operation",
    ))));
    assert_eq!(
        frame,
        Err(
            "Service Connections on this computer doesn\u{2019}t give the installed plugins yet."
                .into()
        )
    );
}

#[test]
fn a_switch_answers_the_state_it_left() {
    assert_eq!(
        switched(Op::PluginAccessGrant, &body("switch", "grant")),
        Ok(State::Granted)
    );
    assert_eq!(
        switched(Op::PluginAccessRevoke, &body("switch", "revoke")),
        Ok(State::None)
    );
    assert!(matches!(
        switched(Op::PluginAccessGrant, br#"{"result":{}}"#),
        Err(Refusal::Unknown(_))
    ));
}

#[test]
fn each_pinned_refusal_reads_as_its_own_reason() {
    for (set_name, case, expected) in [
        ("confirmation", "operator_declined", Refusal::Declined),
        (
            "confirmation",
            "operator_presence_unavailable",
            Refusal::CheckIncomplete,
        ),
        ("confirmation", "route_closed", Refusal::CheckIncomplete),
        ("install", "plugin_not_installed", Refusal::NotInstalled),
        ("install", "plugin_install_changed", Refusal::InstallChanged),
        ("admission", "unknown_agent", Refusal::UnknownAgent),
        ("admission", "fleet_unavailable", Refusal::FleetUnavailable),
        (
            "admission",
            "operator_authority_required",
            Refusal::NotAdmitted,
        ),
        (
            "admission",
            "plugin_access_service_required",
            Refusal::NotAdmitted,
        ),
        ("admission", "missing", Refusal::Other),
        ("commit", "revoke", Refusal::NotWritten),
    ] {
        let reply = body(set_name, case);
        assert_eq!(
            switch_reply(Op::PluginAccessGrant, Ok(reply)),
            Err(expected.clone()),
            "{set_name} {case} in a reply's body"
        );
        // The same refusal in an error frame.
        let error: ErrorBody =
            serde_json::from_value(set(set_name)[case]["error"].clone()).expect("a pinned refusal");
        assert_eq!(
            switch_reply(Op::PluginAccessGrant, Err(CallError::Module(error))),
            Err(expected),
            "{set_name} {case} in an error frame"
        );
    }
}

/// Service Connections' recorded grants of a local server's plugin
/// (`fixtures/connections-local-mcp-v1.6/grant.json`): each request names
/// the server's digest, or leaves it out, exactly as recorded, and each
/// recorded answer reads as its own outcome. A missing digest is refused as
/// a malformed request naming the `server_digest` member; a wrong or
/// outdated one as `server_changed`.
#[test]
fn a_local_servers_grant_is_sent_and_answered_as_recorded() {
    let set: Value = serde_json::from_str(fixture!(
        "plexus-0.1.23-pretag/connections-local-mcp-v1/grant.json"
    ))
    .unwrap();
    for (case, expected) in [
        ("accepted", Ok(State::Granted)),
        ("server_changed", Err(Refusal::ServerChanged)),
        ("entry_changed", Err(Refusal::ServerChanged)),
        ("missing_digest", Err(Refusal::ServerUnchecked)),
    ] {
        let recorded = &set[case];
        let params = &recorded["request"]["params"];
        let request = grant(
            params["agent_id"].as_str().unwrap(),
            params["package"].as_str().unwrap(),
            params["server_digest"].as_str(),
        );
        let sent: Value = serde_json::from_slice(&request.body()).unwrap();
        assert_eq!(sent, recorded["request"], "{case}");
        let reply = serde_json::to_vec(&recorded["reply"]["body"]).unwrap();
        assert_eq!(
            switch_reply(Op::PluginAccessGrant, Ok(reply)),
            expected,
            "{case}"
        );
    }
    // The same refusal in an error frame.
    let error: ErrorBody =
        serde_json::from_value(set["server_changed"]["reply"]["body"]["error"].clone()).unwrap();
    assert_eq!(
        switch_reply(Op::PluginAccessGrant, Err(CallError::Module(error))),
        Err(Refusal::ServerChanged)
    );
    // A malformed request that names another member is no missing digest.
    let mut other = set["missing_digest"]["reply"]["body"].clone();
    other["error"]["field"] = json!("agent_id");
    assert_eq!(
        switched(Op::PluginAccessGrant, &serde_json::to_vec(&other).unwrap()),
        Err(Refusal::Other)
    );
}

/// Service Connections' recorded answers to a signed permission: taken,
/// outdated, and not yet, in a body as recorded and in an error frame.
#[test]
fn a_signed_permission_is_sent_and_answered_as_recorded() {
    use crate::permission_sign::samples::plugins::recorded;
    for (case, expected) in [
        ("grant", Ok(State::Granted)),
        ("changed", Err(Refusal::GrantChanged)),
        ("signer-unknown", Err(Refusal::NotYet)),
    ] {
        let exchange = recorded(case);
        let params = &exchange["request"]["params"];
        let of = |member: &str| params[member].as_str().unwrap();
        let request = grant_signed(of("agent_id"), of("package"), of("container_b64url"));
        let sent: Value = serde_json::from_slice(&request.body()).unwrap();
        assert_eq!(sent, exchange["request"], "{case}");
        let reply = serde_json::to_vec(&exchange["reply"]).unwrap();
        assert_eq!(signed_reply(Ok(reply)), expected, "{case}");
        // The grant this computer's check decides knows none of it.
        let error = &exchange["reply"]["error"];
        if error.is_object() {
            let frame = json!({
                "code": error["code"], "message": error["message"],
                "detail": {"retryable": error["retryable"]},
            });
            let frame = CallError::Module(serde_json::from_value(frame).unwrap());
            assert_eq!(signed_reply(Err(frame)), expected, "{case}");
        }
    }
    for code in ["resync_pending", "state_full"] {
        let reply = json!({"error": {"code": code, "message": "later", "retryable": true}});
        assert_eq!(
            signed_reply(Ok(reply.to_string().into_bytes())),
            Err(Refusal::NotYet)
        );
    }
    // One that can't go away by itself reads as it always did.
    let reply = json!({"error": {"code": "plugin_not_installed", "message": "gone"}});
    assert_eq!(
        signed_reply(Ok(reply.to_string().into_bytes())),
        Err(Refusal::NotInstalled)
    );
    let lost = CallError::OutcomeUnknown("lost".into());
    assert!(matches!(signed_reply(Err(lost)), Err(Refusal::Unknown(_))));
}

#[test]
fn the_list_says_which_access_is_shared() {
    let exchange = crate::permission_sign::samples::plugins::recorded("list");
    let rows = listed(&serde_json::to_vec(&exchange["reply"]).unwrap()).unwrap();
    let shared = Access {
        shared: true,
        ..access("@example/plugin-notes", State::Granted)
    };
    assert_eq!(rows, [shared]);
}

/// The next version names the plugin of every row, granted or not, and also
/// where its permission is one that grants nothing any more.
#[test]
fn the_next_versions_rows_name_their_plugins() {
    let named = |package: &str, state: State, title: &str| Access {
        title: Some(title.into()),
        ..access(package, state)
    };
    let (drive, notion) = ("@cortexkit/plugin-drive", "@cortexkit/plugin-notion");
    let list = fixture!("plexus-0.1.23-pretag/plugin-access-v1/list.json");
    let two = fixture!("plexus-0.1.23-pretag/plugin-access-v1/list-two-grants.json");
    let partial = fixture!("plexus-0.1.23-pretag/plugin-access-v1/list-partial-grant.json");
    let read = |sample: &str, case: Option<&str>| {
        let sample: Value = serde_json::from_str(sample).unwrap();
        let reply = case.map_or(&sample, |case| &sample[case]);
        listed(reply.to_string().as_bytes()).unwrap()
    };
    assert_eq!(read(list, Some("empty")), []);
    assert_eq!(
        read(list, Some("granted")),
        [
            named(drive, State::None, "Drive files"),
            named(notion, State::Granted, "Notion workspace"),
        ]
    );
    for (sample, case, state) in [
        (two, Some("list_before"), State::Granted),
        (two, Some("list_after"), State::None),
        (partial, None, State::None),
    ] {
        assert_eq!(
            read(sample, case),
            [named(notion, state, "Notion workspace")]
        );
    }
}

/// A shared permission's row names its signed record, the same that the row
/// of the Permissions list names.
#[test]
fn a_shared_row_names_the_record_its_permission_comes_from() {
    let exchange: Value =
        serde_json::from_str(fixture!("shared-permissions-writing-v1.2/access-list.json")).unwrap();
    let agent = "agent_0000000000000001";
    let asked: Value = serde_json::from_slice(&list(agent).body()).unwrap();
    assert_eq!(asked, exchange["request"]);
    let read = |reply: &Value| listed(reply.to_string().as_bytes()).unwrap();
    let whole = Access {
        shared: true,
        title: Some("Notes".into()),
        record: Some(Record {
            grant_id: "00000000000000000000000000000001".into(),
            row_key: "agent:agent_0000000000000001|package:@example/plugin-notes|*".into(),
            computers: vec![
                "0000000000000000000000000000000a".into(),
                "0000000000000000000000000000000b".into(),
            ],
        }),
        ..access("@example/plugin-notes", State::Granted)
    };
    assert_eq!(read(&exchange["reply"]), std::slice::from_ref(&whole));
    // A name or a record this app can't read is left out, and the row stays.
    for damaged in [json!(null), json!(7), json!("  "), json!({"grant_id": "a"})] {
        let mut reply = exchange["reply"].clone();
        let row = &mut reply["result"]["plugins"][0];
        row["title"] = damaged.clone();
        row["fleet"] = damaged;
        let bare = Access {
            title: None,
            record: None,
            ..whole.clone()
        };
        assert_eq!(read(&reply), [bare]);
    }
}
