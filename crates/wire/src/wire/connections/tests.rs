use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;

mod local_mcp;

const OVERVIEW: &[u8] =
    include_bytes!("../../../../../fixtures/connections-app-v1.4/overview.json");
const PHONE: &[u8] =
    include_bytes!("../../../../../fixtures/connections-app-v1.4/phone-overview.json");
const WATCH: &[u8] = include_bytes!("../../../../../fixtures/connections-app-v1.4/watch.json");
const LIMITS: &[u8] =
    include_bytes!("../../../../../fixtures/connections-app-v1.4/monthly-limit.json");
const ADMISSION: &[u8] =
    include_bytes!("../../../../../fixtures/connections-app-v1.4/admission.json");

fn sample(file: &[u8]) -> Value {
    serde_json::from_slice(file).expect("a pinned sample")
}

#[test]
fn plexus_0123_overview_still_reads_with_github_app_installation_states() {
    for bytes in [
        fixture_bytes!("plexus-0.1.23-pretag/connections-app-v1/overview-github-app-held.json")
            .as_slice(),
        fixture_bytes!("plexus-0.1.23-pretag/connections-app-v1/overview-github-app-ended.json")
            .as_slice(),
    ] {
        let mut body = sample(bytes);
        let overview = decode_overview(bytes).unwrap();
        assert_eq!(Some(overview.digest.as_str()), body["digest"].as_str());
        assert!(overview.connections_complete);
        assert!(overview.connections.is_empty());
        assert!(overview.bots.is_empty());
        // Desktop gets the repository's standing from github.coverage. A new
        // installation status in the overview must not make the read fail.
        body["github_app"]["status"] = json!("future_status");
        let wrapped = json!({"result": body});
        assert_eq!(
            decode_overview(wrapped.to_string().as_bytes()).unwrap(),
            overview
        );
    }
}

/// A recorded error frame's body, as the client hands it over.
fn refusal(frame: &Value) -> CallError {
    assert_eq!(frame["type"], "Error", "the sample is an error frame");
    let body = &frame["body"];
    let mut error = ErrorBody::new(
        body["code"].as_str().unwrap(),
        body["message"].as_str().unwrap(),
    );
    error.detail = body.get("detail").cloned();
    CallError::Module(error)
}

fn response(frame: &Value) -> Vec<u8> {
    assert_eq!(frame["type"], "Response", "the sample is a response frame");
    serde_json::to_vec(&frame["body"]).unwrap()
}

#[test]
fn the_new_recorded_plugin_is_read_beside_every_existing_row_and_watch_frame() {
    let bytes = include_bytes!("../../../../../fixtures/connections-app-v1.17/overview.json");
    let phone = sample(include_bytes!(
        "../../../../../fixtures/connections-app-v1.17/phone-overview.json"
    ));
    let watch = sample(include_bytes!(
        "../../../../../fixtures/connections-app-v1.17/watch.json"
    ));
    let mut next = decode_overview(bytes).unwrap();
    assert_eq!(next.connections.len(), 8);
    assert_eq!(next, overview_reply(Ok(response(&phone["reply"]))).unwrap());
    let frames = watch["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 4);
    assert_eq!(frames[3]["type"], "StreamEnd");
    let digests: Vec<_> = frames[..3]
        .iter()
        .map(|frame| {
            assert_eq!(frame["type"], "StreamData");
            frame_digest(&serde_json::to_vec(&frame["body"]).unwrap()).unwrap()
        })
        .collect();
    assert_eq!(digests[0], next.digest);
    assert_ne!(digests[0], digests[1]);
    assert_eq!(digests[1], digests[2]);
    let added = next.connections.remove(6);
    assert_eq!(added.plugin.as_deref(), Some("@cortexkit/plugin-mcp"));
    assert_eq!(added.connection_id, "plugin-ck__mcp");
    assert_eq!(
        added.url.as_deref(),
        Some("https://Mcp.example.com/team-a/")
    );
    assert!(next.connections.iter().all(|row| row.url.is_none()));
    let old = decode_overview(OVERVIEW).unwrap();
    assert_ne!(old.digest, next.digest);
    // The newer recording adds `enabled_for` to the plugin's row, which the
    // older one doesn't carry; every other member reads the same.
    let linear = next
        .connections
        .iter()
        .find(|row| row.connection_id == "plugin-ck__linear")
        .unwrap();
    assert_eq!(linear.enabled_for, Some(0));
    let without_counts = |rows: Vec<Connection>| {
        rows.into_iter()
            .map(|row| Connection {
                enabled_for: None,
                ..row
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        without_counts(old.connections),
        without_counts(next.connections)
    );
    assert_eq!(old.bots, next.bots);
    assert_eq!(old.search, next.search);
}

/// A change this app can't read says nothing of the list, and takes neither
/// the counts beside it nor the row away.
#[test]
fn the_newest_change_of_a_tool_list_is_read_or_left_out_alone() {
    let mut body = sample(include_bytes!(
        "../../../../../fixtures/connections-app-v1.17/overview-tools-changed.json"
    ));
    let tools = |body: &Value| {
        let bytes = serde_json::to_vec(body).unwrap();
        decode_overview(&bytes).unwrap().connections[0]
            .tools
            .expect("the counts")
    };
    let recorded = ToolListChange {
        at_ms: 1_797_854_400_000,
        added: 135,
        changed: 0,
        removed: 81,
    };
    let read = tools(&body);
    assert_eq!((read.usable, read.held), (135, 0));
    assert_eq!(read.last_change, Some(recorded));

    let mut with = |change: Value| {
        body["connections"][0]["tools"]["last_change"] = change;
        let read = tools(&body);
        assert_eq!((read.usable, read.held), (135, 0));
        read.last_change
    };
    assert_eq!(
        with(json!({"at_ms": 5, "changed": 2, "renamed": 7})),
        Some(ToolListChange {
            at_ms: 5,
            added: 0,
            changed: 2,
            removed: 0
        }),
        "a count that isn't sent is left unsaid, as 0 is"
    );
    for unknown in [
        json!(null),
        json!("yesterday"),
        json!([1, 2]),
        json!({"added": 135, "changed": 0, "removed": 81}),
        json!({"at_ms": "2026-12-21", "added": 135}),
        json!({"at_ms": 5, "added": -1}),
        json!({"at_ms": 5, "added": {"count": 1}}),
    ] {
        assert_eq!(with(unknown.clone()), None, "{unknown}");
    }
}

#[test]
fn a_server_address_is_part_of_the_decoded_connection() {
    let bytes = include_bytes!("../../../../../fixtures/connections-app-v1.17/overview.json");
    let original = decode_overview(bytes).unwrap();
    let mut changed = sample(bytes);
    let url = &mut changed["connections"][6]["url"];
    assert_eq!(url.as_str(), Some("https://Mcp.example.com/team-a/"));
    *url = json!("https://Mcp.example.com/team-b/");
    let other = decode_overview(&serde_json::to_vec(&changed).unwrap()).unwrap();
    assert_eq!(other.connections.len(), original.connections.len());
    assert!(
        other.connections[6] != original.connections[6],
        "the reader discarded the server path"
    );
}

#[test]
fn addresses_on_the_same_host_stay_distinct_even_if_only_the_slash_changes() {
    let bytes = include_bytes!("../../../../../fixtures/connections-app-v1.17/overview.json");
    let mut body = sample(bytes);
    let connections = body["connections"].as_array_mut().unwrap();
    for (number, url) in [
        "https://Mcp.example.com/team-a",
        "https://mcp.example.com/team-a/",
    ]
    .into_iter()
    .enumerate()
    {
        let mut row = connections[6].clone();
        row["url"] = json!(url);
        row["connection_id"] = json!(format!("other-{number}"));
        row["plugin"] = json!(format!("@example/other-{number}"));
        connections.push(row);
    }
    let (overview, tools) = targets(&body);
    let addresses: Vec<_> = overview
        .connections
        .iter()
        .filter_map(|row| row.url.as_deref())
        .collect();
    assert_eq!(
        addresses,
        [
            "https://Mcp.example.com/team-a/",
            "https://Mcp.example.com/team-a",
            "https://mcp.example.com/team-a/"
        ]
    );
    assert_eq!(
        tools.connection("@cortexkit/plugin-mcp"),
        Some("plugin-ck__mcp")
    );
    assert_eq!(tools.connection("@example/other-0"), Some("other-0"));
    assert_eq!(tools.connection("@example/other-1"), Some("other-1"));
    body["connections"][6]["url"] = json!(42);
    let (remaining, tools) = targets(&body);
    assert_eq!(remaining.connections.len(), 9);
    assert!(tools.connection("@cortexkit/plugin-mcp").is_none());
    assert_eq!(tools.connection("@example/other-1"), Some("other-1"));
}

#[test]
fn the_overview_sample_reads_every_row() {
    let overview = decode_overview(OVERVIEW).unwrap();
    assert_eq!(
        overview.digest,
        "sha256:86ab7b7493af2bfd5a0687150d7a9b92bf3810c2a86e16dac502099b895726e6"
    );
    let states: Vec<_> = overview
        .connections
        .iter()
        .map(|connection| (connection.connection_id.as_str(), connection.state))
        .collect();
    assert_eq!(
        states,
        [
            ("brave", Health::Active),
            ("disabled-connection", Health::Disabled),
            ("needs-key", Health::AuthRequired),
            ("old-connection", Health::Revoked),
            ("pending-connection", Health::Pending),
            ("plugin-ck__linear", Health::Active),
            ("exa", Health::Degraded),
        ]
    );
    assert_eq!(
        overview.connections[0].credential.as_deref(),
        Some("apikey:brave:work")
    );
    assert_eq!(
        overview.connections[5].plugin.as_deref(),
        Some("@cortexkit/plugin-linear")
    );
    assert_eq!(overview.connections[5].credential, None);
    assert_eq!(overview.connections[0].plugin, None);

    assert_eq!(overview.bots.len(), 2);
    let on = &overview.bots[1];
    assert_eq!(on.agent_id, "agent-bot-on");
    assert_eq!(on.app, "bot-on");
    assert_eq!(on.credential.as_deref(), Some("github_app:bot-on"));
    assert!(on.enabled);
    assert_eq!(on.proved_at_ms, Some(1_767_484_800_000));
    assert_eq!(on.repositories, ["example/alpha", "example/zeta"]);
    let off = &overview.bots[0];
    assert!(!off.enabled);
    assert_eq!(off.proved_at_ms, None);
    assert!(off.repositories.is_empty());

    let brave = &overview.search[1];
    assert_eq!(brave.provider, "brave");
    assert_eq!(brave.credential.as_deref(), Some("apikey:brave:work"));
    assert_eq!(brave.monthly_limit, Some(100));
    assert_eq!(brave.used_this_month, Some(1));
    assert_eq!(brave.month_starts_again_ms, Some(1_769_904_000_000));
    let exa = &overview.search[0];
    assert_eq!(exa.connection_id.as_deref(), Some("exa"));
    assert_eq!(overview.search[2].connection_id, None, "kagi names none");
    assert_eq!(exa.monthly_limit, None);
    assert_eq!(exa.used_this_month, Some(1));
    assert_eq!(overview.search[2].used_this_month, Some(0));
}

#[test]
fn the_overview_reads_the_same_wrapped_as_the_management_surface_sends_it() {
    let wrapped = serde_json::to_vec(&json!({ "result": sample(OVERVIEW) })).unwrap();
    assert_eq!(
        decode_overview(&wrapped).unwrap(),
        decode_overview(OVERVIEW).unwrap()
    );
}

#[test]
fn the_phone_response_reads_the_same_overview() {
    let phone = sample(PHONE);
    assert_eq!(phone["request"]["method"], "connections.overview");
    assert_eq!(
        overview_reply(Ok(response(&phone["reply"]))).unwrap(),
        decode_overview(OVERVIEW).unwrap()
    );
}

#[test]
fn the_overview_reads_connection_names_and_account_labels() {
    let rows = decode_overview(OVERVIEW).unwrap().connections;
    let display: Vec<_> = rows
        .iter()
        .map(|row| (row.name.as_deref(), row.account.as_deref()))
        .collect();
    assert_eq!(
        display,
        [
            (Some("brave_rest"), Some("work")),
            (Some("example"), None),
            (Some("example"), None),
            (Some("example"), None),
            (Some("example"), None),
            (Some("Linear"), None),
            (Some("exa_rest"), None),
        ],
        "names and account labels survive the overview reader"
    );
}

#[test]
fn absent_connection_labels_stay_apart_from_empty_labels() {
    let mut body = sample(OVERVIEW);
    let row = body["connections"][0].as_object_mut().unwrap();
    row.remove("name");
    row.insert("account".into(), json!(""));
    let overview = decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap();
    let row = &overview.connections[0];
    assert_eq!(row.name, None);
    assert_eq!(row.account.as_deref(), Some(""));
}

/// The recorded rows of a local server, after each start that failed and
/// after one that didn't.
#[test]
fn a_local_server_says_why_its_last_start_failed() {
    let rows = sample(fixture_bytes!(
        "connections-local-mcp-v1.2/start-errors.json"
    ));
    let read = |which: &str| -> Connection { serde_json::from_value(rows[which].clone()).unwrap() };
    for (which, error, variable) in [
        (
            "credential_unavailable",
            Some("credential_unavailable"),
            Some("FILES_TOKEN"),
        ),
        ("start_failed", Some("start_failed"), None),
        ("server_disabled", Some("server_disabled"), None),
        ("entry_removed", Some("server_not_configured"), None),
        ("recovered", None, None),
    ] {
        let row = read(which);
        assert_eq!(row.start_error.as_deref(), error, "{which}");
        assert_eq!(row.env_var.as_deref(), variable, "{which}");
    }
    // A value that isn't text leaves neither the row nor the rest of it out.
    let mut odd = rows["credential_unavailable"].clone();
    odd["start_error"] = json!(7);
    let odd: Connection = serde_json::from_value(odd).unwrap();
    assert_eq!(odd.start_error, None);
    assert_eq!(odd.env_var.as_deref(), Some("FILES_TOKEN"));
}

#[test]
fn an_unreadable_row_is_left_out_and_the_rest_show() {
    let mut body = sample(OVERVIEW);
    body["connections"][0] = json!({ "credential": 7 });
    body["bots"][0]["enabled"] = json!("yes");
    body["search"][0] = json!(null);
    let overview = decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(overview.connections.len(), 6);
    assert_eq!(overview.bots.len(), 1);
    assert_eq!(overview.search.len(), 2);
}

#[test]
fn a_connection_without_a_state_reads_as_unknown_not_as_working() {
    let mut body = sample(OVERVIEW);
    body["connections"][0]
        .as_object_mut()
        .unwrap()
        .remove("state");
    body["connections"][1]["state"] = json!("hibernating");
    let overview = decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(overview.connections[0].state, Health::Unknown);
    assert_eq!(overview.connections[1].state, Health::Unknown);
}

#[test]
fn an_answer_missing_a_list_or_its_digest_is_not_an_empty_overview() {
    for member in ["connections", "bots", "search", "digest"] {
        let mut body = sample(OVERVIEW);
        body.as_object_mut().unwrap().remove(member);
        assert!(
            decode_overview(&serde_json::to_vec(&body).unwrap()).is_err(),
            "{member} left out"
        );
    }
}

#[test]
fn a_used_count_left_out_is_unknown_not_zero() {
    let mut body = sample(OVERVIEW);
    body["search"][1]
        .as_object_mut()
        .unwrap()
        .remove("used_this_month");
    let overview = decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(overview.search[1].used_this_month, None);
}

#[test]
fn a_refusal_in_the_body_is_a_failed_read() {
    let body = json!({ "result": { "error": { "code": "store_failure", "message": "x" } } });
    assert!(decode_overview(&serde_json::to_vec(&body).unwrap()).is_err());
}

#[test]
fn every_watch_frame_names_a_digest_and_the_stream_ends_cleanly() {
    let watch = sample(WATCH);
    assert_eq!(watch["request"], json!({ "digest": "stale" }));
    let frames = watch["frames"].as_array().unwrap();
    let digests: Vec<String> = frames
        .iter()
        .filter(|frame| frame["type"] == "StreamData")
        .map(|frame| frame_digest(&serde_json::to_vec(&frame["body"]).unwrap()).unwrap())
        .collect();
    assert_eq!(
        digests,
        [
            "sha256:86ab7b7493af2bfd5a0687150d7a9b92bf3810c2a86e16dac502099b895726e6",
            "sha256:110ee907e7789c7fe2ff22410f905e8c6487a559697599316cdea434e2ca5bfb",
            "sha256:110ee907e7789c7fe2ff22410f905e8c6487a559697599316cdea434e2ca5bfb",
        ]
    );
    // The first frame names the digest the overview sample was read under.
    assert_eq!(digests[0], decode_overview(OVERVIEW).unwrap().digest);
    let end = frames.last().unwrap();
    assert_eq!(end["type"], "StreamEnd");
    assert_eq!(end["body"], Value::Null);
}

#[test]
fn a_frame_reads_wrapped_too_and_one_without_a_digest_does_not() {
    assert_eq!(
        frame_digest(br#"{"result":{"digest":"sha256:a"}}"#).unwrap(),
        "sha256:a"
    );
    assert!(frame_digest(br#"{"changed":true}"#).is_err());
}

#[test]
fn the_watch_and_the_limit_name_what_they_change() {
    let (_, _, body) = watch("sha256:a");
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["method"], "connections.watch");
    assert_eq!(body["params"], json!({ "digest": "sha256:a" }));
    let (_, _, body) = set_monthly_limit("brave", Some(1000));
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["method"], "search.set_monthly_limit");
    assert_eq!(
        body["params"],
        json!({ "provider": "brave", "limit": 1000 })
    );
    let (_, _, body) = set_monthly_limit("brave", None);
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        body["params"],
        json!({ "provider": "brave", "limit": null })
    );
    let (_, _, body) = overview();
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["method"], "connections.overview");
    assert_eq!(body["params"], json!({}));
}

#[test]
fn the_limit_samples_read_as_set_replaced_and_cleared() {
    let limits = sample(LIMITS);
    let read = |case: &str| limit_reply(Ok(response(&limits[case])));
    assert_eq!(
        read("set"),
        Ok(LimitSet {
            previous: None,
            limit: Some(5)
        })
    );
    assert_eq!(
        read("replace"),
        Ok(LimitSet {
            previous: Some(5),
            limit: Some(10)
        })
    );
    assert_eq!(
        read("clear"),
        Ok(LimitSet {
            previous: Some(10),
            limit: None
        })
    );
}

#[test]
fn every_limit_refusal_sample_reads_as_its_own_refusal() {
    let limits = sample(LIMITS);
    for (case, expected) in [
        ("invalid_request", LimitRefusal::InvalidRequest),
        ("unknown_provider", LimitRefusal::UnknownProvider),
        ("store_failure", LimitRefusal::StoreFailure),
        ("caller_not_allowed", LimitRefusal::CallerNotAllowed),
    ] {
        assert_eq!(
            limit_reply(Err(refusal(&limits[case]))),
            Err(expected.clone()),
            "{case}"
        );
        // The same refusal in a reply's body reads the same.
        let body =
            serde_json::to_vec(&json!({ "result": { "error": limits[case]["body"] } })).unwrap();
        assert_eq!(decode_limit(&body), Err(expected), "{case} in a body");
    }
    assert_eq!(
        limits["store_failure"]["body"]["detail"]["retryable"],
        json!(true)
    );
}

#[test]
fn an_answer_missing_a_member_may_have_changed_the_limit() {
    assert_eq!(
        decode_limit(br#"{"provider":"brave","limit":5}"#),
        Err(LimitRefusal::Unknown)
    );
    assert_eq!(decode_limit(b"not json"), Err(LimitRefusal::Unknown));
}

#[test]
fn the_admission_samples_refuse_every_caller_but_the_app() {
    let admission = sample(ADMISSION);
    let cases = admission.as_object().unwrap();
    assert!(cases.len() >= 8);
    for (name, case) in cases {
        match case.get("refusal") {
            Some(frame) => {
                // A refused watch or bind leaves the page saying Service
                // Connections can't be read, and refuses a limit.
                assert!(overview_reply(Err(refusal(frame))).is_err(), "{name}");
                let refused = limit_reply(Err(refusal(frame))).unwrap_err();
                let code = frame["body"]["code"].as_str().unwrap();
                let expected = match code {
                    "caller_not_allowed" => LimitRefusal::CallerNotAllowed,
                    _ => LimitRefusal::Other,
                };
                assert_eq!(refused, expected, "{name}");
            }
            None => {
                // The paired app's write goes through.
                assert_eq!(
                    limit_reply(Ok(response(&case["limit"]))),
                    Ok(LimitSet {
                        previous: None,
                        limit: Some(5)
                    }),
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn a_transient_refusal_is_busy_and_an_unknown_one_is_other() {
    let mut error = ErrorBody::new("zz_unknown", "x");
    error.detail = Some(json!({ "class": "transient" }));
    assert_eq!(
        limit_reply(Err(CallError::Module(error))),
        Err(LimitRefusal::Busy)
    );
    assert_eq!(
        limit_reply(Err(CallError::Module(ErrorBody::new("zz_unknown", "x")))),
        Err(LimitRefusal::Other)
    );
}

/// The five connection and search samples are byte for byte the ones of the
/// earlier tag `connections-app-v1.3`, as its `SHA256SUMS` listed them, and
/// the current `SHA256SUMS` lists them the same; the tests above read them
/// as before.
#[test]
fn the_connection_and_search_samples_are_unchanged_from_the_earlier_tag() {
    use sha2::{Digest as _, Sha256};
    let earlier = [
        (
            "admission.json",
            ADMISSION,
            "1cfa4028cb6d4e12f5b8c5000700113833ecc505eb41a1bc4070b76a5b3e149d",
        ),
        (
            "monthly-limit.json",
            LIMITS,
            "b0196ff49d77cfa38d53159242380539f3a3304de11545b92c16cca55e796d11",
        ),
        (
            "overview.json",
            OVERVIEW,
            "d8033764ef2c9bfeee5819542b65dc683250e033083c797a6659a1cd8d846902",
        ),
        (
            "phone-overview.json",
            PHONE,
            "eb142daf7d4d860941a5c65d520da4e7c3a5582f0d9f7fd59357dbd9d2e618af",
        ),
        (
            "watch.json",
            WATCH,
            "85d0ea4457c110127c4d22789c493951cd92d9617714533278a2dfa2346386b4",
        ),
    ];
    let sums = include_str!("../../../../../fixtures/connections-app-v1.4/SHA256SUMS");
    for (name, bytes, sum) in earlier {
        assert_eq!(format!("{:x}", Sha256::digest(bytes)), sum, "{name}");
        assert!(
            sums.lines().any(|line| line == format!("{sum}  {name}")),
            "{name}"
        );
    }
}

/// The overview, with the targets read beside it from one body.
fn targets(body: &Value) -> (Overview, ToolTargets) {
    overview_and_targets(Ok(serde_json::to_vec(body).unwrap())).unwrap()
}

const LINEAR: &str = "@cortexkit/plugin-linear";

#[test]
fn the_overview_sample_names_the_one_plugin_connection_and_reads_as_before() {
    let (overview, read) = targets(&sample(OVERVIEW));
    assert_eq!(read.connection(LINEAR), Some("plugin-ck__linear"));
    // Exact names only, and connections without a plugin are no one's.
    for other in [
        "@cortexkit/plugin-linea",
        "@CortexKit/plugin-linear",
        "",
        "brave",
    ] {
        assert_eq!(read.connection(other), None, "{other}");
    }
    assert_eq!(overview, decode_overview(OVERVIEW).unwrap());
    assert_eq!(
        overview_and_targets(Ok(OVERVIEW.to_vec())).unwrap().0,
        overview_reply(Ok(OVERVIEW.to_vec())).unwrap()
    );
    let wrapped = json!({ "result": sample(OVERVIEW) });
    assert_eq!(targets(&wrapped), (overview, read));
}

/// The overview sample with `row` added to its connections.
fn with_connection(row: Value) -> Value {
    let mut body = sample(OVERVIEW);
    body["connections"].as_array_mut().unwrap().push(row);
    body
}

/// A row the overview can't read that might be the plugin's, or that repeats
/// its connection id, leaves the plugin with no connection; health and
/// search show as they did without it.
#[test]
fn a_row_left_out_that_may_be_the_plugins_leaves_it_no_connection() {
    let unreadable = |plugin: Option<Value>, id: Value| {
        let mut row = json!({ "connection_id": id, "credential": 7, "state": "active" });
        if let Some(plugin) = plugin {
            row["plugin"] = plugin;
        }
        row
    };
    let cases = [
        (
            "the plugin repeated",
            unreadable(Some(json!(LINEAR)), json!("x")),
        ),
        ("the plugin missing", unreadable(None, json!("x"))),
        ("the plugin null", unreadable(Some(json!(null)), json!("x"))),
        (
            "the plugin a number",
            unreadable(Some(json!(3)), json!("x")),
        ),
        (
            "the id repeated",
            unreadable(Some(json!("@other/plugin")), json!("plugin-ck__linear")),
        ),
        ("not a row", json!("plugin-ck__linear")),
    ];
    let mut before = decode_overview(OVERVIEW).unwrap();
    assert!(before.connections_complete);
    // The readable rows stay identical. Only the evidence that names
    // are unique is lost when the additional row can't be decoded.
    before.connections_complete = false;
    for (case, row) in cases {
        let (overview, read) = targets(&with_connection(row));
        assert_eq!(read.connection(LINEAR), None, "{case}");
        assert_eq!(overview, before, "{case}: the row is left out as before");
    }
    // A row left out that names another plugin with its own id says nothing
    // about this one.
    let (_, read) = targets(&with_connection(unreadable(
        Some(json!("@other/plugin")),
        json!("other"),
    )));
    assert_eq!(read.connection(LINEAR), Some("plugin-ck__linear"));
    assert_eq!(
        read.connection("@other/plugin"),
        None,
        "its row is left out"
    );
}

#[test]
fn readable_rows_that_repeat_the_plugin_or_its_id_leave_it_no_connection() {
    let linear = sample(OVERVIEW)["connections"][5].clone();
    assert_eq!(linear["plugin"], LINEAR);
    let mut second_account = linear.clone();
    second_account["connection_id"] = json!("plugin-ck__linear-2");
    second_account["account"] = json!("work");
    let mut same_id = sample(OVERVIEW)["connections"][0].clone();
    same_id["connection_id"] = json!("plugin-ck__linear");
    for (case, row) in [
        ("a second connection of the plugin", second_account),
        ("another connection with its id", same_id),
    ] {
        let (overview, read) = targets(&with_connection(row));
        assert_eq!(read.connection(LINEAR), None, "{case}");
        assert_eq!(overview.connections.len(), 8, "{case}: health still shows");
    }

    let mut body = sample(OVERVIEW);
    body["connections"][5]["connection_id"] = json!("");
    assert_eq!(targets(&body).1.connection(LINEAR), None, "an empty id");

    // Health plays no part: an unknown or failing state still has a target.
    let mut body = sample(OVERVIEW);
    body["connections"][5]["state"] = json!("hibernating");
    assert_eq!(
        targets(&body).1.connection(LINEAR),
        Some("plugin-ck__linear")
    );
}

const LACKING: &[u8] =
    include_bytes!("../../../../../fixtures/connections-missing-scopes-v1/overview.json");
const ADDED: &[u8] = include_bytes!(
    "../../../../../fixtures/connections-missing-scopes-v1/watch-permission-added.json"
);

/// The recorded overview's Gmail row, changed by `change`, as it reads.
fn gmail(change: impl FnOnce(&mut Value)) -> Connection {
    let mut body = sample(LACKING);
    change(&mut body["connections"][1]);
    // Wrapped, as the management surface sends it.
    let body = serde_json::to_vec(&json!({ "result": body })).unwrap();
    let overview = decode_overview(&body).unwrap();
    assert!(overview.connections_complete, "the row is never left out");
    overview.connections[1].clone()
}

#[test]
fn the_recorded_missing_permissions_are_read_and_gone_once_they_were_added() {
    let modify = "https://www.googleapis.com/auth/gmail.modify";
    let settings = "https://www.googleapis.com/auth/gmail.settings.basic";
    let overview = decode_overview(LACKING).unwrap();
    let [calendar, gmail] = &overview.connections[..] else {
        panic!("two recorded connections")
    };
    assert_eq!(calendar.credential, gmail.credential, "one sign-in");
    assert!(calendar.missing().is_empty());
    assert_eq!(gmail.state, Health::Active);
    assert_eq!(gmail.missing_scopes, [modify, settings]);
    let words: Vec<_> = gmail
        .missing()
        .into_iter()
        .map(|scope| (scope.scope, scope.label.unwrap()))
        .collect();
    assert_eq!(
        words,
        [
            (
                modify.to_owned(),
                "Read and change your email, and send email".to_owned()
            ),
            (
                settings.to_owned(),
                "See and change your email settings and filters".to_owned()
            ),
        ]
    );

    let added = sample(ADDED);
    let after = decode_overview(&serde_json::to_vec(&added["overview"]).unwrap()).unwrap();
    assert_eq!(
        frame_digest(&serde_json::to_vec(&added["frame"]["body"]).unwrap()).unwrap(),
        after.digest
    );
    assert!(after.connections.iter().all(|row| row.missing().is_empty()));
    assert_eq!(after.connections[0], *calendar);
}

/// The words count only where they name the very same permissions. Which are
/// missing never depends on them.
#[test]
fn words_for_other_permissions_than_the_missing_ones_are_left_out() {
    let recorded = gmail(|_| {});
    let label = |row: &Connection, at: usize| row.missing()[at].label.clone();
    let without_one = gmail(|row| {
        row["missing_access"][1]
            .as_object_mut()
            .unwrap()
            .remove("label");
    });
    assert!(label(&without_one, 0).is_some());
    assert_eq!(label(&without_one, 1), None);
    let blank = gmail(|row| row["missing_access"][1]["label"] = json!(" "));
    assert_eq!(label(&blank, 1), None);

    for change in [
        (|row: &mut Value| {
            row.as_object_mut().unwrap().remove("missing_access");
        }) as fn(&mut Value),
        |row| {
            row["missing_access"].as_array_mut().unwrap().pop();
        },
        |row| row["missing_access"][1]["scope"] = json!("mail.other"),
        |row| row["missing_access"].as_array_mut().unwrap().reverse(),
        |row| row["missing_access"] = json!("words"),
        |row| row["missing_access"][0] = json!(1),
    ] {
        let row = gmail(change);
        assert_eq!(row.missing_scopes, recorded.missing_scopes);
        assert_eq!(row.missing().len(), 2);
        assert!(row.missing().iter().all(|scope| scope.label.is_none()));
    }
}

#[test]
fn a_malformed_list_of_missing_permissions_is_as_if_absent() {
    let many: Vec<String> = (0..65).map(|n| format!("scope-{n}")).collect();
    for malformed in [
        json!(null),
        json!("mail.modify"),
        json!(["mail.modify", 1]),
        json!(["mail.modify", " "]),
        json!({ "scopes": ["mail.modify"] }),
        json!(many),
    ] {
        let row = gmail(|row| row["missing_scopes"] = malformed.clone());
        assert!(row.missing().is_empty(), "{malformed}");
        assert_eq!(row.state, Health::Active);
    }
}
