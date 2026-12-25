//! Adding a plugin update's new permissions to a saved Google Workspace or
//! Slack sign-in from a card's row: what Continue sends, what the input
//! gate is asked to allow, which accounts it may name, and the lines a
//! sign-in that didn't finish ends with.

use super::*;
use crate::connect::Need;
use crate::panes::catalog::review::rescope;
use crate::sign_ins::words;
use crate::wire::projects::review::Scope;

fn need(provider: &str) -> Need {
    Need {
        provider: provider.into(),
        connect_ref: "<connect-ref-1>".into(),
        resource: None,
    }
}

fn account(id: &str, provider: &str, identity: &str) -> Value {
    let mut row = row(id, "ok");
    row["provider"] = json!(provider);
    row["identity"] = json!(identity);
    row
}

fn scope(scope: &str, label: Option<&str>) -> Scope {
    Scope {
        scope: scope.into(),
        label: label.map(str::to_owned),
    }
}

/// The new permissions of the published Google Mail update that widens
/// its scopes, and one more without a label.
fn scopes() -> Vec<Scope> {
    vec![
        scope(
            "https://www.googleapis.com/auth/gmail.compose",
            Some("Manage your drafts and send email"),
        ),
        scope("mail.example/metadata", None),
    ]
}

/// A route whose Sign-ins & keys list holds two Google Workspace accounts
/// and a Notion one.
fn listed() -> Route {
    let mut route = Route::new();
    route.list(vec![
        account(
            "oauth:google-workspace",
            "google-workspace",
            "ada@example.com",
        ),
        account(
            "oauth:google-workspace:work",
            "google-workspace",
            "ada@work.example",
        ),
        account("oauth:notion", "notion", "ada@example.com"),
        account("oauth:slack", "slack", "ada"),
    ]);
    route
}

fn start(route: &mut Route, need: &Need, account: &str, scopes: Vec<Scope>) -> Option<WriteId> {
    let need = need.clone();
    let account = account.to_owned();
    route.action(Press::Direct, move |state, input| {
        state.start_rescope(&need, "Google Workspace", &account, scopes, input)
    })
}

/// Continue sends one `login.start` naming the picked account's id, the
/// service, `replace: true` and exactly the new permissions as plain scope
/// strings, with no sign-in app.
#[test]
fn continue_sends_the_picked_account_and_only_the_new_scope_strings() {
    let mut route = listed();
    let workspace = need("google-workspace");
    let id = start(
        &mut route,
        &workspace,
        "oauth:google-workspace:work",
        scopes(),
    )
    .expect("the sign-in starts");
    assert_eq!(
        route.writes,
        [(
            id.generation,
            WriteKind::Start,
            json!({"method": "login.start", "params": {
                "provider": "google-workspace",
                "id": "oauth:google-workspace:work",
                "replace": true,
                "scopes": [
                    "https://www.googleapis.com/auth/gmail.compose",
                    "mail.example/metadata",
                ],
            }}),
        )]
    );
    assert_eq!(
        route.state.panel().and_then(Panel::connect),
        Some(&workspace)
    );
}

/// The gate is asked to allow exactly that account and those permissions:
/// a press for one account or set of permissions never authorises another.
#[test]
fn the_gate_operation_names_the_account_and_the_scopes() {
    let one = rescope::operation("oauth:google-workspace", &["a", "b"]);
    assert_eq!(one.kind, "login.start");
    assert_eq!(one.target, "22:oauth:google-workspace1:a1:b");
    assert_eq!(one.choice, words::CONTINUE);
    assert_ne!(
        one.target,
        rescope::operation("oauth:google-workspace:work", &["a", "b"]).target
    );
    assert_ne!(
        one.target,
        rescope::operation("oauth:google-workspace", &["a"]).target
    );
    // A scope holding a space never reads as two.
    assert_ne!(
        rescope::operation("oauth:slack", &["channels read"]).target,
        rescope::operation("oauth:slack", &["channels", "read"]).target
    );
}

/// An account the list doesn't hold for the service, another service, a
/// server address, no permissions, a permission twice or more than one
/// sign-in can ask for start nothing and send nothing.
#[test]
fn only_a_listed_account_of_google_workspace_or_slack_is_signed_in_to_again() {
    let mut route = listed();
    let workspace = need("google-workspace");
    assert_eq!(
        start(&mut route, &workspace, "oauth:notion", scopes()),
        None
    );
    assert_eq!(
        start(
            &mut route,
            &workspace,
            "oauth:google-workspace:gone",
            scopes()
        ),
        None
    );
    assert_eq!(
        start(&mut route, &need("notion"), "oauth:notion", scopes()),
        None
    );
    let mut served = need("google-workspace");
    served.resource = Some("https://mcp.example.test/mcp".into());
    assert_eq!(
        start(&mut route, &served, "oauth:google-workspace", scopes()),
        None
    );
    assert_eq!(
        start(&mut route, &workspace, "oauth:google-workspace", Vec::new()),
        None
    );
    let twice = vec![scopes()[0].clone(), scopes()[0].clone()];
    assert_eq!(
        start(&mut route, &workspace, "oauth:google-workspace", twice),
        None
    );
    let many: Vec<Scope> = (0..=rescope::MOST_SCOPES)
        .map(|at| scope(&format!("scope-{at}"), None))
        .collect();
    assert_eq!(
        start(&mut route, &workspace, "oauth:google-workspace", many),
        None
    );
    assert!(route.writes.is_empty());
    assert!(route.state.panel().is_none());

    // Slack is signed in to again the same way.
    assert!(start(&mut route, &need("slack"), "oauth:slack", scopes()).is_some());
}

fn live(route: &mut Route) {
    let id = start(
        route,
        &need("google-workspace"),
        "oauth:google-workspace:work",
        scopes(),
    )
    .unwrap();
    route.start_reply(
        id,
        json!({"result": {"session": "s-1", "mode": "loopback", "url": "https://accounts.example/"}}),
    );
}

/// A sign-in the account didn't allow every permission in names the missing
/// ones by the review's labels, a scope without a label by itself; one
/// made to another account than the one picked asks whether that account
/// may replace it, and says so once the vault refuses it after a yes. None
/// of them reaches the Sign-ins & keys list.
#[test]
fn an_unfinished_sign_in_names_the_missing_permissions_or_the_other_account() {
    let mut route = listed();
    live(&mut route);
    route.session_event(json!({"result": {"event": "failed", "reason": "scope_not_granted",
        "missing_scopes": ["https://www.googleapis.com/auth/gmail.compose", "mail.example/metadata"]}}));
    assert_eq!(
        route.state.panel().and_then(Panel::problem),
        Some(
            "These permissions weren\u{2019}t allowed, so nothing was changed: Manage your drafts \
             and send email; mail.example/metadata."
        )
    );
    assert!(route.state.list_notice().is_none());

    let mut route = listed();
    live(&mut route);
    route.session_event(json!({"result": {"event": "failed", "reason": "account_changed"}}));
    let panel = route.state.panel().unwrap();
    assert_eq!(panel.problem(), None);
    assert_eq!(
        panel.account_question(),
        Some(&words::account_question(Some("ada@work.example")))
    );
    let asked = panel.id();
    let again = route
        .action(Press::Direct, |s, i| s.replace_account(asked, i))
        .expect("the yes starts the sign-in again");
    let mut params = route.writes[0].2.clone();
    params["params"]["replace_account"] = json!(true);
    assert_eq!(route.writes[1].2, params);
    route.start_reply(
        again,
        json!({"result": {"session": "s-2", "mode": "loopback", "url": "https://accounts.example/"}}),
    );
    route.session_event(json!({"result": {"event": "failed", "reason": "account_changed"}}));
    assert!(route.state.list_notice().is_none());
    assert_eq!(
        route.state.panel().and_then(Panel::problem),
        Some(
            "You signed in to a different account than the one you picked, so nothing was \
             changed."
        )
    );

    for (reason, line) in [
        (
            "client_mismatch",
            "Google Workspace answered for a different sign-in app. Nothing was changed.",
        ),
        (
            "refresh_token_missing",
            "Google Workspace didn\u{2019}t give a lasting sign-in. Nothing was changed. Try \
             again.",
        ),
    ] {
        let mut route = listed();
        live(&mut route);
        route.session_event(json!({"result": {"event": "failed", "reason": reason}}));
        assert_eq!(route.state.panel().and_then(Panel::problem), Some(line));
    }
}

/// The vault refusing the permissions before the browser opens says so;
/// after a failed sign-in, Continue may start the same row's sign-in again.
#[test]
fn a_refused_start_says_so_and_a_failed_row_may_start_again() {
    let mut route = listed();
    let id = start(
        &mut route,
        &need("google-workspace"),
        "oauth:google-workspace",
        scopes(),
    )
    .unwrap();
    route.start_reply(id, refusal("scope_not_allowed"));
    assert_eq!(
        route.state.panel().and_then(Panel::problem),
        Some("The vault doesn\u{2019}t allow one of the permissions asked for.")
    );
    assert!(
        start(
            &mut route,
            &need("google-workspace"),
            "oauth:google-workspace",
            scopes()
        )
        .is_some()
    );
}

/// A finished sign-in records which account took the permissions for the
/// row, and keeps out of the Sign-ins & keys list.
#[test]
fn a_finished_sign_in_records_the_account_for_its_row() {
    let mut route = listed();
    live(&mut route);
    route.session_event(
        json!({"result": {"event": "done", "id": "oauth:google-workspace:work",
        "identity": {"account_id": null, "email": "ada@work.example", "org_name": null},
        "notes": []}}),
    );
    assert!(route.state.panel().is_none());
    let workspace = need("google-workspace");
    assert_eq!(
        route.state.rescoped(&workspace),
        Some("oauth:google-workspace:work")
    );
    assert_eq!(route.state.rescoped(&need("slack")), None);
    assert_eq!(route.state.opened_row(), None);
}

/// The vault's recorded samples of signing in again to a saved Google
/// Workspace or Slack account to add permissions, from the real handlers
/// with stand-in providers (the vault's `own-client-rescope-v1` tag).
fn recorded() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/own-client-rescope-v1/cases.json"
    ))
    .unwrap()
}

/// What a replayed case must end with on the row.
enum Ending {
    /// The sign-in finished and the account took the permissions.
    Done,
    /// The row names the permissions the account didn't allow.
    NotGranted,
    /// The row asks whether the other account may replace the saved one.
    Asks,
    /// The row shows this line.
    Says(&'static str),
}

/// Every recorded case replays: the `login.start` Continue builds for the
/// recorded account and new permissions is the recorded request, member
/// for member, and each refusal and failed ending shows the app's own
/// sentence. The recorded list row is the account the person picked; for a
/// `not_found` case the list still showed the account when it was picked,
/// so the row is moved to the id the vault no longer holds. A
/// `not_found_by_id` case names no provider, which Continue always names,
/// so only its refusal is replayed, on the request that names it.
#[test]
fn every_recorded_case_replays_with_its_request_and_its_sentence() {
    let samples = recorded();
    let cases = samples["cases"].as_object().unwrap();
    assert_eq!(cases.len(), 16);
    for (name, case) in cases {
        let (provider, kind) = name.split_once('_').unwrap();
        let mut request = case["request"].clone();
        if kind == "not_found_by_id" {
            assert!(request["params"].get("provider").is_none(), "{name}");
            request["params"]["provider"] = json!(provider);
        }
        let params = &request["params"];
        let id = params["id"].as_str().unwrap();
        let mut row =
            cases[&format!("{provider}_added_scopes")]["connectors.list_row_before"].clone();
        row["id"] = json!(id);
        let asked: Vec<Scope> = params["scopes"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(at, scope)| {
                let scope = scope.as_str().unwrap();
                // The first permission carries a label, as a review's
                // usually does; the rest are named by their scope.
                let label = (at == 0).then(|| format!("Label of {scope}"));
                Scope {
                    scope: scope.into(),
                    label,
                }
            })
            .collect();

        let mut route = Route::new();
        // The vault's recorded catalog, which names the entries these
        // accounts are kept under: the recorded rows name no provider.
        let catalog: Value = serde_json::from_str(include_str!(
            "../../../../../../fixtures/login-providers-own-client-v1/login-providers.json"
        ))
        .unwrap();
        route.reply(
            &route.read(ReadKind::Providers),
            catalog["cases"]["desktop"]["body"].clone(),
        );
        route.list(vec![row]);
        let id = start(&mut route, &need(provider), id, asked.clone())
            .unwrap_or_else(|| panic!("{name}: Continue starts"));
        assert_eq!(route.writes.len(), 1, "{name}");
        assert_eq!(route.writes[0].1, WriteKind::Start, "{name}");
        assert_eq!(route.writes[0].2, request, "{name}: the request");

        route.start_reply(id, case["reply"]["body"].clone());
        if let Some(terminal) = case.get("terminal") {
            route.session_event(terminal["body"].clone());
        }
        let missing: Vec<String> = case["terminal"]["body"]["missing_scopes"]
            .as_array()
            .map(|missing| {
                missing
                    .iter()
                    .map(|scope| {
                        let scope = scope.as_str().unwrap();
                        match asked.iter().find(|asked| asked.scope == scope) {
                            Some(Scope {
                                label: Some(label), ..
                            }) => label.clone(),
                            _ => scope.to_owned(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let not_granted = format!(
            "These permissions weren\u{2019}t allowed, so nothing was changed: {}.",
            missing.join("; ")
        );
        let ending = match kind {
            "added_scopes" => Ending::Done,
            "account_changed" => Ending::Asks,
            "scope_not_allowed_malformed" | "scope_not_allowed_over_64" => {
                Ending::Says("The vault doesn\u{2019}t allow one of the permissions asked for.")
            }
            "not_found" | "not_found_by_id" => Ending::Says(rescope::GONE),
            "login_port_busy" => Ending::Says(
                "The vault couldn\u{2019}t open the browser sign-in on this computer. Try again \
                 in a moment.",
            ),
            "scope_not_granted" => Ending::NotGranted,
            other => panic!("{name}: a case this test doesn't know: {other}"),
        };
        match ending {
            Ending::Done => {
                assert!(route.state.panel().is_none(), "{name}");
                assert_eq!(
                    route.state.rescoped(&need(provider)),
                    params["id"].as_str(),
                    "{name}"
                );
            }
            Ending::NotGranted => {
                assert_eq!(missing.len(), 2, "{name}");
                assert_eq!(
                    route.state.panel().and_then(Panel::problem),
                    Some(not_granted.as_str()),
                    "{name}"
                );
            }
            Ending::Asks => {
                let saved = case["connectors.list_row_before"]["identity"].as_str();
                assert!(saved.is_some(), "{name}");
                assert_eq!(
                    route.state.panel().and_then(Panel::account_question),
                    Some(&words::account_question(saved)),
                    "{name}"
                );
            }
            Ending::Says(line) => {
                assert_eq!(
                    route.state.panel().and_then(Panel::problem),
                    Some(line),
                    "{name}"
                );
            }
        }
        // Nothing the vault said reaches the Sign-ins & keys list.
        assert!(route.state.list_notice().is_none(), "{name}");
        println!("{name}: pass");
    }
}

/// Add permission sends what Continue would for the same account and
/// permissions. A sign-in that ended well is kept for its need until the
/// next one for that need, and calls for a new read of the vault's list.
#[test]
fn add_permission_keeps_what_ended_well_until_the_need_is_signed_in_for_again() {
    let mut route = listed();
    let gmail = need("google-workspace");
    let add = |route: &mut Route, need: &Need, account: &str| {
        let (need, account) = (need.clone(), account.to_owned());
        route.action(Press::Direct, move |state, input| {
            state.start_add_permission(&need, "Google Workspace", &account, scopes(), input)
        })
    };
    let names: Vec<String> = scopes().into_iter().map(|scope| scope.scope).collect();
    let id = add(&mut route, &gmail, "oauth:google-workspace").expect("the sign-in starts");
    assert_eq!(
        route.writes[0].2["params"],
        json!({"provider": "google-workspace", "id": "oauth:google-workspace",
               "replace": true, "scopes": names})
    );
    assert_eq!(route.state.granted(&gmail), None);
    assert_eq!(
        add(&mut route, &gmail, "oauth:google-workspace"),
        None,
        "a second press while the first is under way sends nothing"
    );
    route.start_reply(
        id,
        json!({"result": {"session": "s-1", "mode": "loopback", "url": "https://accounts.example/"}}),
    );
    let read = route.state.highest_list_sequence();
    route.session_event(
        json!({"result": {"event": "done", "id": "oauth:google-workspace",
        "identity": {"account_id": null, "email": "ada@example.com", "org_name": null},
        "notes": []}}),
    );
    assert_eq!(route.state.highest_list_sequence(), read + 1);
    let granted = route.state.granted(&gmail).expect("it ended well").clone();
    assert_eq!(granted.account, "oauth:google-workspace");
    assert_eq!(granted.scopes, names);
    assert!(granted.again);
    assert!(!route.state.list_read_since(&granted), "not answered yet");
    assert_eq!(route.state.granted(&need("slack")), None);

    // A sign-in for another need leaves it; one for the same need doesn't.
    let slack = add(&mut route, &need("slack"), "oauth:slack").expect("another need");
    assert!(route.state.granted(&gmail).is_some());
    route.start_reply(slack, refusal("scope_not_allowed"));
    route.action(Press::Direct, |state, input| {
        state.close(super::super::Close::Panel, input)
    });
    add(&mut route, &gmail, "oauth:google-workspace").expect("the same need again");
    assert_eq!(route.state.granted(&gmail), None);
}
