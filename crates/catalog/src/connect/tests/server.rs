//! A generic MCP server's rows, each bound to its exact address: one row
//! per address a review names, the vault asked about each address as
//! written, each row reading only its own answer, and a sign-in started,
//! waited on, failed and started again for that address alone. Replies
//! follow the vault's recorded shapes (`desktop-mcp-signin-v1`).

use crate::sign_ins::rows::{RowAction, row_buttons};
use crate::sign_ins::state::Close;
use crate::wire::login::server;
use crate::wire::projects::review;

use super::*;

const TEAM_A: &str = "https://Mcp.example.com/team-a";
const TEAM_B: &str = "https://Mcp.example.com/team-b";
/// The same server as [`TEAM_B`], written in lower case.
const LOWER_B: &str = "https://mcp.example.com/team-b";
/// The same server as [`TEAM_B`], with a final slash.
const SLASH_B: &str = "https://Mcp.example.com/team-b/";
/// The two addresses share a reference but not a sign-in.
const REVIEW_REF: &str = "11111111111111111111111111111111";

fn listed(provider: &str, consumer: &str, resource: Option<&str>) -> review::Need {
    review::Need {
        provider: provider.into(),
        consumer: consumer.into(),
        connect_ref: REVIEW_REF.to_owned().try_into().unwrap(),
        resource: resource.map(str::to_owned),
        package: "@example/flow-with-service".into(),
        version: "1.0.0".into(),
    }
}

/// Two addresses on one host and a separate provider with its own sign-in.
fn two_addresses() -> Vec<Need> {
    review_needs(&[
        listed("mcp", "prefrontal", Some(TEAM_A)),
        listed("mcp", "prefrontal", Some(TEAM_B)),
        listed("notion", "prefrontal", None),
    ])
}

#[test]
fn overview_two_addresses_match_the_exact_approved_review() {
    use crate::wire::connections::{Health, decode_overview};
    let rows = decode_overview(fixture_bytes!(
        "connections-app-v1.17/overview-two-addresses.json"
    ))
    .unwrap()
    .connections;
    let needs = two_addresses();
    assert_eq!(
        needs,
        [
            server_need(Some(TEAM_A)),
            server_need(Some(TEAM_B)),
            notion()
        ]
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].url, needs[0].resource);
    assert_eq!(rows[1].url, needs[1].resource);
    assert_eq!(
        (rows[0].state, rows[0].account.as_deref()),
        (Health::Active, Some("team-a"))
    );
    assert_eq!(
        (rows[1].state, rows[1].credential.as_deref()),
        (Health::AuthRequired, None)
    );
    assert_ne!(rows[0].connection_id, rows[1].connection_id);
    assert_ne!(rows[0].plugin, rows[1].plugin);
}

fn signin_cases() -> Value {
    serde_json::from_slice(fixture_bytes!("desktop-mcp-signin-v1/cases.json")).unwrap()
}

/// The recorded reply of the vault's case `case`, as JSON.
fn recorded(case: &str) -> Value {
    let cases = signin_cases();
    serde_json::from_str(
        cases["cases"][case]["replies"][0]["body_utf8"]
            .as_str()
            .unwrap(),
    )
    .unwrap()
}

/// The vault's recorded describe of two addresses on one host, its
/// addresses replaced by `answers` in the recorded entries' shape, beside
/// Notion connected in a known provider's shape.
fn server_answer(answers: &[(&str, bool)]) -> Vec<u8> {
    let mut body = recorded("describe_stored_resources");
    let entries = body["result"]["resources"].clone();
    let shape = |connected: bool| {
        entries
            .as_object()
            .unwrap()
            .values()
            .find(|entry| entry["connected"] == json!(connected))
            .unwrap()
            .clone()
    };
    let result = &mut body["result"];
    result["providers"]["notion"] =
        json!({"connected": true, "display_name": "Notion", "mode": "browser"});
    result["resources"] = answers
        .iter()
        .map(|(address, connected)| ((*address).to_owned(), shape(*connected)))
        .collect::<serde_json::Map<_, _>>()
        .into();
    serde_json::to_vec(&body).unwrap()
}

fn server_need(resource: Option<&str>) -> Need {
    Need {
        provider: server::PROVIDER.into(),
        connect_ref: REVIEW_REF.into(),
        resource: resource.map(str::to_owned),
    }
}

fn notion() -> Need {
    Need {
        provider: "notion".into(),
        connect_ref: REVIEW_REF.into(),
        resource: None,
    }
}

fn asked(needs: &[Need], body: &[u8]) -> Describe {
    let mut describe = Describe::default();
    let read = describe.want(needs, 0, true).unwrap();
    assert!(describe.reply(read.id, Ok(body)));
    describe
}

fn params(read: DescribeRead) -> Value {
    let (_, _, body) = read.request;
    let sent: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(sent["method"], "connect.describe");
    sent["params"].clone()
}

/// A generic record for `resource` in the vault's recorded row shape, under
/// the id a new sign-in to it is kept under, signed in as `identity` when
/// the vault names one.
fn generic(resource: &str, identity: Option<&str>) -> Value {
    let mut row = recorded("list_connectors_after_notice")["result"]["rows"][1].clone();
    row["id"] = json!(server::new_id(resource).unwrap());
    row["resource"] = json!(resource);
    if let Some(identity) = identity {
        row["identity"] = json!(identity);
    }
    row
}

/// A row as the person reads it: name, address, line and what stands at
/// its end.
type Shown = (String, Option<String>, Option<String>, End);

fn shown_rows(needs: &[Need], describe: &Describe, vault: &Vault) -> Vec<Shown> {
    section(needs, describe, vault)
        .rows
        .into_iter()
        .map(|row| (row.name, row.address, row.line, row.end))
        .collect()
}

fn row_of(name: &str, address: Option<&str>, line: Option<&str>, end: End) -> Shown {
    (
        name.into(),
        address.map(str::to_owned),
        line.map(str::to_owned),
        end,
    )
}

/// A press on Sign in\u{2026} for `need`; the start's id when one is sent.
fn press(vaulted: &mut Vaulted, need: &Need) -> Option<WriteId> {
    press_with(vaulted, need, ConnectMethod::SignIn)
}

fn press_with(vaulted: &mut Vaulted, need: &Need, method: ConnectMethod) -> Option<WriteId> {
    let now = vaulted.now;
    // Callers used to hand every server row the vault's "MCP server" name;
    // `start_connect` replaces it for showing with the host.
    let effect = vaulted.vault.start_connect(
        need,
        "MCP server",
        method,
        Input {
            gate: &mut vaulted.gate,
            press: Press::Direct,
            now,
        },
    );
    let started = effect.is_some();
    vaulted.take(effect);
    started.then(|| vaulted.writes.last().unwrap().0)
}

/// Preserve the recorded server address exactly. Adding another address on
/// the same host and a separate provider keeps the review's row order.
#[test]
fn a_review_keeps_a_row_for_each_address_on_one_server_in_its_order() {
    let review = server_review();
    assert_eq!(
        review_needs(&review.needs),
        [Need {
            provider: "mcp".into(),
            connect_ref: "<connect-ref-1>".into(),
            resource: Some("https://Mcp.example.com/Team-A/mcp".into()),
        }]
    );
    assert_eq!(
        two_addresses(),
        [
            server_need(Some(TEAM_A)),
            server_need(Some(TEAM_B)),
            notion()
        ]
    );
    // Only needs alike in all three merge: case and a final slash make
    // other addresses. Another provider's address is not its own row's.
    assert_eq!(
        review_needs(&[
            listed("mcp", "prefrontal", Some(TEAM_B)),
            listed("mcp", "prefrontal", Some(LOWER_B)),
            listed("mcp", "basal", Some(TEAM_B)),
            listed("mcp", "prefrontal", Some(SLASH_B)),
            listed("notion", "prefrontal", Some("https://mcp.notion.com/mcp")),
            listed("notion", "basal", None),
            listed("mcp", "prefrontal", None),
        ]),
        [
            server_need(Some(TEAM_B)),
            server_need(Some(LOWER_B)),
            server_need(Some(SLASH_B)),
            notion(),
            server_need(None),
        ]
    );
}

/// The open cards' addresses are asked about once each, exactly as
/// written, beside the generic provider; an address no sign-in may be
/// started for is never asked about; a changed set asks again, and the
/// answer to the read it replaced changes nothing.
#[test]
fn the_vault_is_asked_about_each_exact_address_beside_the_generic_provider() {
    let first = [
        server_need(Some(TEAM_B)),
        notion(),
        server_need(Some(TEAM_A)),
        server_need(Some(TEAM_B)),
        server_need(Some("http://mcp.example.test/team/mcp")),
        server_need(None),
    ];
    let mut describe = Describe::default();
    let read = describe.want(&first, 0, true).unwrap();
    let stale = read.id;
    assert_eq!(
        params(read),
        json!({"providers": ["mcp", "notion"], "resources": [TEAM_A, TEAM_B]})
    );
    assert!(
        describe.want(&first, 0, true).is_none(),
        "the same ask is out"
    );
    // A second window's review needs another spelling of team B.
    let both = [first.as_slice(), &[server_need(Some(LOWER_B))]].concat();
    let second = describe.want(&both, 0, true).unwrap();
    let id = second.id;
    assert_eq!(
        params(second)["resources"],
        json!([TEAM_A, TEAM_B, LOWER_B])
    );
    let vault = Vaulted::new().vault;
    let answer = server_answer(&[(TEAM_A, true), (TEAM_B, false), (LOWER_B, false)]);
    assert!(!describe.reply(stale, Ok(&answer)));
    assert!(section(&first, &describe, &vault).rows.is_empty());
    assert!(describe.reply(id, Ok(&answer)));
    // Each window's rows come once the answer covers its addresses.
    assert_eq!(section(&first, &describe, &vault).rows.len(), first.len());
    assert_eq!(section(&both, &describe, &vault).rows.len(), both.len());
    // A third address no answer covers yet holds that card's rows back.
    let third = [server_need(Some(SLASH_B))];
    assert!(section(&third, &describe, &vault).rows.is_empty());
    // The Sign-ins & keys watch reported a change: asked again.
    assert!(describe.want(&both, 1, true).is_some());
    // Without a server's address, no `resources` member at all.
    let mut plain = Describe::default();
    assert_eq!(
        params(plain.want(&[notion(), server_need(None)], 0, true).unwrap()),
        json!({"providers": ["mcp", "notion"]})
    );
}

/// Each address reads its own answer: connected, not connected, or, for
/// an address the answer leaves out, not checked; a connected address is
/// signed in as its one record's account. An address no sign-in may be
/// started for can't be connected, and is shown only when that is safe.
/// Neither of the last two offers a button.
#[test]
fn each_address_row_reads_only_the_answer_for_that_very_address() {
    let mut vaulted = Vaulted::new();
    vaulted.list(vec![
        generic(TEAM_A, Some("Alex")),
        account("oauth:notion", "notion", "alex@example.com"),
    ]);
    let wanted = [
        server_need(Some(TEAM_A)),
        server_need(Some(TEAM_B)),
        server_need(Some(LOWER_B)),
        server_need(Some(SLASH_B)),
        notion(),
        server_need(Some("http://mcp.example.test/team/mcp")),
        server_need(Some("https://user:secret@mcp.example.com/x")),
        server_need(None),
    ];
    let describe = asked(&wanted, &server_answer(&[(TEAM_A, true), (TEAM_B, false)]));
    // With no title known for the page, each server row takes its address's
    // host (or "Server" where it names no host), never the vault's one name.
    assert_eq!(
        shown_rows(&wanted, &describe, &vaulted.vault),
        [
            row_of(
                "Mcp.example.com",
                Some(TEAM_A),
                Some("Signed in as Alex"),
                End::Connected
            ),
            row_of("Mcp.example.com", Some(TEAM_B), None, End::SignIn),
            row_of(
                "mcp.example.com",
                Some(LOWER_B),
                Some(UNCHECKED),
                End::Nothing
            ),
            row_of(
                "Mcp.example.com",
                Some(SLASH_B),
                Some(UNCHECKED),
                End::Nothing
            ),
            row_of(
                "Notion",
                None,
                Some("Signed in as alex@example.com"),
                End::Connected
            ),
            row_of(
                "mcp.example.test",
                Some("http://mcp.example.test/team/mcp"),
                Some(CANT_CONNECT),
                End::Nothing
            ),
            row_of("mcp.example.com", None, Some(CANT_CONNECT), End::Nothing),
            row_of("Server", None, Some(CANT_CONNECT), End::Nothing),
        ]
    );
    // A provider-wide answer for the generic provider, were the vault to
    // send one, connects no address.
    let mut body: Value = serde_json::from_slice(&server_answer(&[(TEAM_A, true)])).unwrap();
    body["result"]["providers"]["mcp"]["connected"] = json!(true);
    let describe = asked(&wanted, &serde_json::to_vec(&body).unwrap());
    let rows = shown_rows(&wanted, &describe, &vaulted.vault);
    assert_eq!(rows[1].2.as_deref(), Some(UNCHECKED));
    assert_eq!(rows[1].3, End::Nothing);
}

/// Past the 32 addresses one describe names, an address goes unasked, and
/// its row says it couldn't check rather than offering a sign-in.
#[test]
fn an_address_past_the_limit_is_not_asked_about_or_offered() {
    let many: Vec<Need> = (0..=MOST_RESOURCES)
        .map(|n| server_need(Some(format!("https://mcp.example.com/{n:02}").as_str())))
        .collect();
    let mut describe = Describe::default();
    let read = describe.want(&many, 0, true).unwrap();
    let id = read.id;
    let sent = params(read);
    let asked: Vec<&str> = sent["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|address| address.as_str().unwrap())
        .collect();
    assert_eq!(asked.len(), MOST_RESOURCES);
    let last = many.last().unwrap().resource.as_deref().unwrap();
    assert!(!asked.contains(&last));
    let answers: Vec<(&str, bool)> = asked.iter().map(|address| (*address, false)).collect();
    assert!(describe.reply(id, Ok(&server_answer(&answers))));
    let rows = section(&many, &describe, &Vaulted::new().vault).rows;
    assert_eq!(rows.len(), many.len());
    assert!(
        rows[..MOST_RESOURCES]
            .iter()
            .all(|row| row.end == End::SignIn)
    );
    let past = rows.last().unwrap();
    assert_eq!(
        (past.line.as_deref(), &past.end),
        (Some(UNCHECKED), &End::Nothing)
    );
}

/// "Signed in as" names the account only of the one usable record made
/// for this very address, and only when the vault names who it is.
#[test]
fn a_connected_address_names_only_the_one_record_made_for_it() {
    let wanted = [server_need(Some(TEAM_A))];
    let describe = asked(&wanted, &server_answer(&[(TEAM_A, true)]));
    let line = |rows: Vec<Value>| {
        let mut vaulted = Vaulted::new();
        vaulted.list(rows);
        section(&wanted, &describe, &vaulted.vault).rows[0]
            .line
            .clone()
    };
    let alex = || generic(TEAM_A, Some("Alex"));
    assert_eq!(line(vec![alex()]), Some("Signed in as Alex".into()));
    // No identity: no line, never the id, its label or the host.
    assert_eq!(line(vec![generic(TEAM_A, None)]), None);
    assert_eq!(line(vec![generic(TEAM_A, Some("  "))]), None);
    // The vault's code for the address names nobody.
    let code = generic(TEAM_A, Some("mcp.example.com-0a1b2c3d"));
    assert_eq!(line(vec![code]), None);
    // Two records for the address: the row doesn't guess.
    let mut sam = generic(TEAM_A, Some("Sam"));
    sam["id"] = json!("oauth:mcp:personal");
    sam["incarnation"] = json!("00000000000000000000000000000009");
    assert_eq!(line(vec![alex(), sam]), None);
    // A record that disagrees about what it is counts against a guess too.
    let mut odd = generic(TEAM_A, Some("Sam"));
    odd["id"] = json!("oauth:mcp:odd");
    odd["provider"] = json!("notion");
    assert_eq!(line(vec![alex(), odd]), None);
    // Records for other spellings of the address are not this one's.
    assert_eq!(
        line(vec![
            generic("https://mcp.example.com/team-a", Some("Alex")),
            generic("https://Mcp.example.com/team-a/", Some("Alex")),
        ]),
        None
    );
    // A hosted provider's sign-in at the same address is an ordinary one.
    let mut hosted = account("oauth:notion", "notion", "alex@example.com");
    hosted["resource"] = json!(TEAM_A);
    assert_eq!(line(vec![alex(), hosted]), Some("Signed in as Alex".into()));
}

/// The press on team B's Sign in\u{2026} sends one `login.start` naming the
/// generic provider, team B's exact address and the id the rule gives it,
/// with no card reference; only team B's row waits. Another address on the
/// same server can't start while it is open, its failure is team B's alone,
/// and a press on team B again sends the same request anew. A late answer
/// to the first start changes nothing.
#[test]
fn a_sign_in_starts_for_the_exact_address_under_its_own_id_and_is_that_rows_alone() {
    let mut vaulted = Vaulted::new();
    vaulted.list(vec![generic(TEAM_A, Some("Alex"))]);
    let wanted = [
        server_need(Some(TEAM_A)),
        server_need(Some(TEAM_B)),
        server_need(Some(SLASH_B)),
    ];
    let describe = asked(
        &wanted,
        &server_answer(&[(TEAM_A, true), (TEAM_B, false), (SLASH_B, false)]),
    );
    let first = press(&mut vaulted, &server_need(Some(TEAM_B))).expect("a start");
    let sent = json!({"method": "login.start", "params": {
        "provider": "mcp",
        "resource": TEAM_B,
        "id": "oauth:mcp:mcp.example.com-e6c08829",
        "replace": false,
    }});
    assert_eq!(vaulted.writes.len(), 1);
    assert_eq!(vaulted.writes[0].1, sent);
    assert_eq!(
        vaulted.vault.panel().unwrap().connect(),
        Some(&server_need(Some(TEAM_B)))
    );
    let rows = |vaulted: &Vaulted| shown_rows(&wanted, &describe, &vaulted.vault);
    assert_eq!(
        rows(&vaulted),
        [
            row_of(
                "Mcp.example.com",
                Some(TEAM_A),
                Some("Signed in as Alex"),
                End::Connected
            ),
            row_of("Mcp.example.com", Some(TEAM_B), Some(SIGNING), End::Waiting),
            row_of("Mcp.example.com", Some(SLASH_B), None, End::SignIn),
        ]
    );
    assert!(press(&mut vaulted, &server_need(Some(SLASH_B))).is_none());
    vaulted.started(
        first,
        json!({"session": "s-1", "mode": "loopback", "url": "https://issuer.example.test/authorize"}),
    );
    assert_eq!(vaulted.pages, 0, "receiving a link must not launch it");
    let open = vaulted.vault.press_page(
        first,
        Input {
            gate: &mut vaulted.gate,
            press: Press::Direct,
            now: vaulted.now,
        },
    );
    vaulted.take(open);
    assert_eq!(
        vaulted.pages, 1,
        "Open browser opens the selected page once"
    );
    vaulted.event(json!({"event": "failed", "reason": "cancelled"}));
    let cancelled = "The sign-in was cancelled. Nothing was changed.";
    assert_eq!(
        rows(&vaulted)[1..],
        [
            row_of(
                "Mcp.example.com",
                Some(TEAM_B),
                Some(cancelled),
                End::SignIn
            ),
            row_of("Mcp.example.com", Some(SLASH_B), None, End::SignIn),
        ]
    );
    assert!(
        press(&mut vaulted, &server_need(Some(SLASH_B))).is_none(),
        "another address doesn't take over team B's failed sign-in"
    );
    let again = press(&mut vaulted, &server_need(Some(TEAM_B))).expect("a start again");
    assert_eq!(vaulted.writes.len(), 2);
    assert_eq!(vaulted.writes[1].1, sent);
    vaulted.started(
        first,
        json!({"session": "s-late", "mode": "loopback", "url": "https://issuer.example.test/authorize"}),
    );
    assert_eq!(vaulted.pages, 1, "a late answer opens nothing");
    assert_eq!(
        *vaulted.vault.panel().unwrap().phase(),
        PanelPhase::Starting
    );
    vaulted.started(
        again,
        json!({"session": "s-2", "mode": "loopback", "url": "https://issuer.example.test/authorize"}),
    );
    vaulted.event(json!({"event": "done", "id": "oauth:mcp:mcp.example.com-e6c08829", "identity": {}, "notes": []}));
    assert!(vaulted.vault.panel().is_none());
    assert!(vaulted.vault.opened_row().is_none());
    assert_eq!(vaulted.writes.len(), 2, "nothing is sent again on its own");
}

/// No address a sign-in may be started for, an address with another
/// provider, or a key for a server: nothing is sent.
#[test]
fn nothing_starts_for_an_address_no_sign_in_may_be_started_for() {
    let mut vaulted = Vaulted::new();
    for need in [
        server_need(None),
        server_need(Some("http://mcp.example.test/team/mcp")),
        server_need(Some("https://mcp.example.test/team/mcp#fragment")),
        server_need(Some(" https://Mcp.example.com/team-a")),
        server_need(Some("https://user@Mcp.example.com/team-a")),
        Need {
            resource: Some(TEAM_A.into()),
            ..notion()
        },
    ] {
        assert!(press(&mut vaulted, &need).is_none(), "{:?}", need.resource);
    }
    assert!(
        press_with(
            &mut vaulted,
            &server_need(Some(TEAM_A)),
            ConnectMethod::AddKey { media: None }
        )
        .is_none()
    );
    assert!(vaulted.writes.is_empty());
    assert!(vaulted.vault.panel().is_none());
}

/// A page other than an install card (the Catalog's Sign in again for a
/// connection that names no sign-in) signs in only to an address a
/// sign-in may be started for, as written, under its own reference; it
/// follows that sign-in in a card row's words, offering it again once it
/// ends without connecting.
#[test]
fn a_page_outside_a_card_signs_in_to_its_exact_address_and_follows_it() {
    const PLUGIN: &str = "@cortexkit/plugin-notion";
    let need = crate::connect::server_need(PLUGIN, TEAM_B).expect("a need");
    assert_eq!(
        need,
        Need {
            provider: server::PROVIDER.into(),
            connect_ref: PLUGIN.into(),
            resource: Some(TEAM_B.into()),
        }
    );
    for address in [
        "",
        "http://mcp.example.test/team/mcp",
        " https://Mcp.example.com/team-a",
    ] {
        assert_eq!(
            crate::connect::server_need(PLUGIN, address),
            None,
            "{address}"
        );
    }
    let mut vaulted = Vaulted::new();
    assert_eq!(progress(&need, "Notion", &vaulted.vault), None);
    let first = press(&mut vaulted, &need).expect("a start");
    assert_eq!(
        vaulted.writes[0].1,
        json!({"method": "login.start", "params": {
            "provider": "mcp",
            "resource": TEAM_B,
            "id": "oauth:mcp:mcp.example.com-e6c08829",
            "replace": false,
        }})
    );
    assert_eq!(
        progress(&need, "Notion", &vaulted.vault),
        Some((Some(SIGNING.into()), End::Waiting))
    );
    assert_eq!(
        progress(&server_need(Some(TEAM_B)), "Notion", &vaulted.vault),
        None,
        "a card's need for the same address is another need"
    );
    vaulted.started(
        first,
        json!({"session": "s-1", "mode": "loopback", "url": "https://issuer.example.test/authorize"}),
    );
    vaulted.event(json!({"event": "failed", "reason": "cancelled"}));
    assert_eq!(
        progress(&need, "Notion", &vaulted.vault),
        Some((
            Some("The sign-in was cancelled. Nothing was changed.".into()),
            End::SignIn
        ))
    );
}
/// address it was made for; a hosted provider's row with an address is
/// still signed in again by its id alone. A generic record with no usable
/// address offers no Sign in again and starts nothing, and a press drawn
/// for a record whose address has since changed starts nothing either.
#[test]
fn signing_a_generic_record_in_again_names_its_own_id_and_address() {
    let mut vaulted = Vaulted::new();
    let mut made = generic(TEAM_A, Some("Alex"));
    made["status"] = json!({"state": "needs_sign_in"});
    let made_id = made["id"].as_str().unwrap().to_owned();
    let mut hosted = account("oauth:notion", "notion", "alex@example.com");
    hosted["resource"] = json!("https://mcp.notion.com/mcp");
    hosted["status"] = json!({"state": "needs_sign_in"});
    let mut lost = generic(TEAM_B, None);
    lost["id"] = json!("oauth:mcp:lost");
    lost.as_object_mut().unwrap().remove("resource");
    lost["status"] = json!({"state": "needs_sign_in"});
    vaulted.list(vec![made.clone(), hosted, lost]);
    let again = |vaulted: &mut Vaulted, key: &crate::sign_ins::state::RowKey| {
        let now = vaulted.now;
        let effect = vaulted.vault.start_row(
            key,
            RowAction::SignInAgain,
            Input {
                gate: &mut vaulted.gate,
                press: Press::Direct,
                now,
            },
        );
        let started = effect.is_some();
        vaulted.take(effect);
        started
    };
    let close = |vaulted: &mut Vaulted| {
        let now = vaulted.now;
        vaulted.vault.close(
            Close::Panel,
            Input {
                gate: &mut vaulted.gate,
                press: Press::Direct,
                now,
            },
        );
    };
    let key = |vaulted: &Vaulted, id: &str| vaulted.vault.row_key(id).unwrap();

    let made_key = key(&vaulted, &made_id);
    assert!(again(&mut vaulted, &made_key));
    assert_eq!(
        vaulted.writes.last().unwrap().1,
        json!({"method": "login.start", "params": {
            "provider": "mcp", "id": made_id, "resource": TEAM_A, "replace": true,
        }})
    );
    close(&mut vaulted);
    let hosted_key = key(&vaulted, "oauth:notion");
    assert!(again(&mut vaulted, &hosted_key));
    assert_eq!(
        vaulted.writes.last().unwrap().1,
        json!({"method": "login.start", "params": {"id": "oauth:notion", "replace": true}})
    );
    close(&mut vaulted);
    assert_eq!(vaulted.writes.len(), 2);

    let rows = vaulted.vault.rows().unwrap();
    let buttons = |id: &str| {
        let row = rows.iter().find(|row| row.id == id).unwrap();
        [false, true]
            .into_iter()
            .flat_map(|opened| row_buttons(row, opened, None))
            .map(|button| button.action)
            .collect::<Vec<_>>()
    };
    assert!(buttons(&made_id).contains(&RowAction::SignInAgain));
    assert!(!buttons("oauth:mcp:lost").contains(&RowAction::SignInAgain));
    let lost_key = key(&vaulted, "oauth:mcp:lost");
    assert!(!again(&mut vaulted, &lost_key));

    // The record's address changed between the press's drawing and the press.
    let drawn = key(&vaulted, &made_id);
    made["resource"] = json!(SLASH_B);
    vaulted.list(vec![made]);
    assert!(!again(&mut vaulted, &drawn));
    assert_eq!(vaulted.writes.len(), 2, "nothing more was sent");
}

/// One recorded review from `fixtures/catalog-review-v2/`, read through
/// the app's own review reader.
fn recorded_review(file: &str, case: &str) -> crate::wire::projects::review::Review {
    use crate::wire::Op;
    use crate::wire::projects::review::{Reply, review_reply};

    let rows: Value = serde_json::from_str(file).unwrap();
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["case"] == case)
        .unwrap_or_else(|| panic!("no recorded case {case}"));
    let bytes = row["reply_bytes"].as_str().unwrap().as_bytes().to_vec();
    match review_reply(Op::CatalogReviewPrepare, Ok(bytes)) {
        Reply::Read(review) => review,
        other => panic!("not a review: {other:?}"),
    }
}

fn start_named(vaulted: &mut Vaulted, need: &Need, name: &str) -> Option<WriteId> {
    let now = vaulted.now;
    let effect = vaulted.vault.start_connect(
        need,
        name,
        ConnectMethod::SignIn,
        Input {
            gate: &mut vaulted.gate,
            press: Press::Direct,
            now,
        },
    );
    let started = effect.is_some();
    vaulted.take(effect);
    started.then(|| vaulted.writes.last().unwrap().0)
}

/// The vault's `discovery_unusable` refusal: it sends code
/// `discovery_failed` and tells the two apart by class `permanent`.
fn discovery_unusable_refusal() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "result": {"error": {"class": "permanent", "code": "discovery_failed", "message": "vault words"}}
    }))
    .unwrap()
}

fn loopback() -> Value {
    json!({"session": "s-linear", "mode": "loopback", "url": "https://issuer.example.test/authorize"})
}

/// A generic server's row, its tile letter and its panel's words all take
/// the plugin title the review shows, never the vault's "MCP server".
#[test]
fn recorded_reviews_name_a_servers_rows_and_sign_in_by_the_plugins_title() {
    let cases = [
        (
            fixture!("catalog-review-v2/agent-plugin-server.json"),
            "agent-plugin-server-prepare",
        ),
        (
            fixture!("catalog-review-v2/agent-plugin-third-party.json"),
            "agent-plugin-third-party-prepare",
        ),
        // The plugin needing the server is a dependency of the reviewed
        // skill: its own card in the review names it "Linear".
        (
            fixture!("catalog-review-v2/agent-plugin-third-party-dependency.json"),
            "agent-plugin-third-party-dependency-prepare",
        ),
        // The manifest gave no title; the plugin's card in the review still
        // shows its service's name, "Linear".
        (
            fixture!("catalog-review-v2/sections.json"),
            "app-plugin-from-server",
        ),
    ];
    for (file, case) in cases {
        let review = recorded_review(file, case);
        let titles = Titles::of_review(&review, |_, _| None);
        let needs: Vec<Need> = review_needs(&review.needs)
            .into_iter()
            .filter(|need| need.provider == server::PROVIDER)
            .collect();
        assert!(!needs.is_empty(), "{case}");
        let addresses: Vec<&str> = needs
            .iter()
            .filter_map(|need| need.resource.as_deref())
            .collect();
        let answer: Vec<_> = addresses.iter().map(|address| (*address, false)).collect();
        let describe = asked(&needs, &server_answer(&answer));

        let mut vaulted = Vaulted::new();
        let rows = section_named(&needs, &describe, &vaulted.vault, &titles).rows;
        assert_eq!(rows.len(), needs.len(), "{case}");
        for (row, need) in rows.iter().zip(&needs) {
            assert_eq!(row.name, "Linear", "{case}");
            assert_eq!(row.initial, "L", "{case}");
            assert_eq!(row.address.as_deref(), need.resource.as_deref(), "{case}");
            assert_eq!(row.end, End::SignIn, "{case}");
        }

        // Pressing the first row starts its sign-in and its panel speaks of
        // "Linear".
        let need = &needs[0];
        let id = start_named(&mut vaulted, need, &rows[0].name).expect("a start");
        vaulted.started(id, loopback());
        let panel = vaulted.vault.panel().unwrap();
        let words = panel.words().unwrap();
        assert_eq!(words.title, "Finish signing in to Linear in your browser");
        assert_eq!(
            section_named(&needs, &describe, &vaulted.vault, &titles).rows[0]
                .line
                .as_deref(),
            Some(SIGNING)
        );

        // discovery_unusable on a fresh start names "Linear" on the row and
        // in the panel alike.
        let mut vaulted = Vaulted::new();
        let id = start_named(&mut vaulted, need, &rows[0].name).expect("a start");
        let reply = discovery_unusable_refusal();
        let effects = vaulted.vault.start_reply(id, Ok(&reply));
        vaulted.take(effects);
        let problem = "Linear doesn\u{2019}t describe its sign-in in a way CortexKit can use.";
        let panel = vaulted.vault.panel().unwrap();
        assert_eq!(panel.problem(), Some(problem), "{case}");
        assert_eq!(panel.words().unwrap().text, problem, "{case}");
        let row = &section_named(&needs, &describe, &vaulted.vault, &titles).rows[0];
        assert_eq!(row.name, "Linear", "{case}");
        assert_eq!(row.line.as_deref(), Some(problem), "{case}");
        assert_eq!(row.end, End::SignIn, "{case}");
    }
}

/// Without a title the name is the address's host; neither the vault's
/// "MCP server" nor "mcp" is ever shown, and another provider keeps the
/// vault's name.
#[test]
fn without_a_title_a_server_row_shows_its_host_and_other_providers_keep_theirs() {
    let need = Need {
        provider: server::PROVIDER.into(),
        connect_ref: REVIEW_REF.into(),
        resource: Some("https://mcp.airtable.example.com/mcp".into()),
    };
    for titles in [
        Titles::default(),
        Titles::of_page(Some("MCP server".into())),
        Titles::of_page(Some("mcp".into())),
        Titles::of_page(Some("MCP".into())),
        Titles::of_page(Some("  ".into())),
    ] {
        assert_eq!(titles.name(&need), "mcp.airtable.example.com");
    }
    assert_eq!(
        server_name(None, Some("https://mcp.airtable.example.com:8443/mcp?x=1")),
        "mcp.airtable.example.com"
    );
    // A host spelled simply "mcp" is never shown alone either: the address
    // itself stands in.
    let mcp_host_address = format!("https://{}/mcp", server::PROVIDER);
    assert_eq!(server_name(None, Some(&mcp_host_address)), mcp_host_address);
    assert_eq!(
        server_name(Some("MCP server"), Some(&mcp_host_address)),
        mcp_host_address
    );
    assert_eq!(server_name(None, None), "Server");

    // Another provider keeps the vault's name even when the page has a
    // heading title.
    let mut body: Value = serde_json::from_slice(&server_answer(&[(
        "https://mcp.airtable.example.com/mcp",
        false,
    )]))
    .unwrap();
    body["result"]["providers"]["notion"] =
        json!({"connected": false, "display_name": "Notion", "mode": "browser"});
    let wanted = [need.clone(), notion()];
    let describe = asked(&wanted, &serde_json::to_vec(&body).unwrap());
    let rows = section_named(
        &wanted,
        &describe,
        &Vaulted::new().vault,
        &Titles::of_page(Some("Airtable".into())),
    )
    .rows;
    assert_eq!(rows[0].name, "Airtable");
    assert_eq!(rows[1].name, "Notion");
}

/// Two servers of one plugin both carry its title with their own addresses,
/// each press starts its own sign-in, and two packages sharing one address
/// keep the first one's title without their rows merging.
#[test]
fn two_servers_of_one_plugin_and_two_packages_on_one_address_keep_their_rows() {
    let first_ref = "11111111111111111111111111111111";
    let second_ref = "22222222222222222222222222222222";
    let one = "https://shared.example.com/one";
    let two = "https://shared.example.com/two";

    // Build from a recorded review with two plugin packages in its facts:
    // `@example/first` ("First service") and `@example/second` ("Second
    // service").
    let raw: Value =
        serde_json::from_str(fixture!("catalog-review-v2/agent-plugin-server.json")).unwrap();
    let mut body: Value = serde_json::from_slice(
        raw.as_array()
            .unwrap()
            .iter()
            .find(|row| row["case"] == "agent-plugin-server-prepare")
            .unwrap()["reply_bytes"]
            .as_str()
            .unwrap()
            .as_bytes(),
    )
    .unwrap();
    let result = &mut body["result"];
    let mut first_fact = result["sections"][0]["facts"][0].clone();
    first_fact["package"] = json!("@example/first");
    first_fact["version"] = json!("1.0.0");
    first_fact["connector"]["name"] = json!("First service");
    let mut second_fact = first_fact.clone();
    second_fact["package"] = json!("@example/second");
    second_fact["connector"]["name"] = json!("Second service");
    result["sections"][0]["facts"] = json!([first_fact, second_fact]);
    let listed: Vec<Value> = [
        ("@example/first", first_ref, one),
        ("@example/first", first_ref, two),
        ("@example/second", second_ref, one),
    ]
    .into_iter()
    .map(|(package, reference, resource)| {
        json!({
            "connect_ref": reference, "consumer": "plexus", "package": package,
            "version": "1.0.0", "provider": "mcp", "resource": resource,
        })
    })
    .collect();
    result["needs"] = Value::Array(listed);

    // Decode through the live reader, then read the needs from it.
    use crate::wire::Op;
    use crate::wire::projects::review::{Reply, review_reply};
    let review = match review_reply(
        Op::CatalogReviewPrepare,
        Ok(serde_json::to_vec(&body).unwrap()),
    ) {
        Reply::Read(review) => review,
        other => panic!("not a review: {other:?}"),
    };
    // `review_needs` takes the review's `Need` list as the dialog holds it.
    let needs = review_needs(&review.needs);
    assert_eq!(
        needs.len(),
        3,
        "two rows may share an address and still differ by reference"
    );

    let titles = Titles::of_review(&review, |_, _| None);
    let describe = asked(&needs, &server_answer(&[(one, false), (two, false)]));
    let mut vaulted = Vaulted::new();
    let rows = section_named(&needs, &describe, &vaulted.vault, &titles).rows;
    assert_eq!(rows.len(), 3);
    for row in &rows {
        assert_eq!(row.name, "First service", "first package's title wins");
        assert_eq!(row.initial, "F");
    }
    assert_eq!(rows[0].address.as_deref(), Some(one));
    assert_eq!(rows[1].address.as_deref(), Some(two));
    // Two rows with the same title (and even the same address) stay two needs.
    assert_eq!(rows[0].name, rows[2].name);
    assert_ne!(rows[0].need, rows[2].need);

    let start_resource = |body: &Value| body["params"]["resource"].as_str().unwrap().to_owned();
    let starts: Vec<Value> = vaulted
        .writes
        .iter()
        .map(|(_, body)| body.clone())
        .filter(|body| body["method"] == "login.start")
        .collect();
    assert!(starts.is_empty());

    // Press each row in turn (closing the earlier sign-in in between): each
    // starts for its own exact address and its own need.
    for (index, expected) in [(0, one), (1, two), (2, one)] {
        let row_need = rows[index].need.clone();
        let id = start_named(&mut vaulted, &row_need, &rows[index].name).expect("a start");
        let now = vaulted.now;
        assert_eq!(vaulted.vault.panel().unwrap().connect(), Some(&row_need));
        assert_eq!(vaulted.vault.panel().unwrap().id(), id);
        let sent: Vec<Value> = vaulted
            .writes
            .iter()
            .map(|(_, body)| body)
            .filter(|body| body["method"] == "login.start")
            .cloned()
            .collect();
        assert_eq!(sent.len(), index + 1);
        assert_eq!(start_resource(&sent[index]), expected);
        assert_eq!(
            sent[index]["params"]["id"],
            json!(server::new_id(expected).unwrap())
        );
        let closed = vaulted.vault.close(
            Close::Panel,
            Input {
                gate: &mut vaulted.gate,
                press: Press::Direct,
                now,
            },
        );
        vaulted.take(closed);
        assert!(vaulted.vault.panel().is_none());
    }
}

/// A title arriving after a server sign-in started changes its words and
/// its problem sentence, and leaves its session, need, phase and later
/// presses untouched.
#[test]
fn a_title_arriving_while_a_sign_in_is_open_changes_only_the_words() {
    let need = Need {
        provider: server::PROVIDER.into(),
        connect_ref: REVIEW_REF.into(),
        resource: Some("https://mcp.airtable.example.com/mcp".into()),
    };
    let describe = asked(
        std::slice::from_ref(&need),
        &server_answer(&[("https://mcp.airtable.example.com/mcp", false)]),
    );
    let host_titles = Titles::default();
    let row = &section_named(
        std::slice::from_ref(&need),
        &describe,
        &Vaulted::new().vault,
        &host_titles,
    )
    .rows[0];
    assert_eq!(row.name, "mcp.airtable.example.com");

    let mut vaulted = Vaulted::new();
    let first = start_named(&mut vaulted, &need, &row.name).expect("a start");
    vaulted.started(first, loopback());
    let (panel_id, page_before) = {
        let panel = vaulted.vault.panel().unwrap();
        assert_eq!(
            panel.words().unwrap().title,
            "Finish signing in to mcp.airtable.example.com in your browser"
        );
        (panel.id(), panel.verification_page().map(str::to_owned))
    };

    assert!(vaulted.vault.reword_connect_server(&need, "Airtable"));
    assert!(
        !vaulted.vault.reword_connect_server(&need, "Airtable"),
        "an unchanged name writes nothing"
    );
    {
        let panel = vaulted.vault.panel().unwrap();
        assert_eq!(panel.id(), panel_id);
        assert_eq!(panel.connect(), Some(&need));
        assert_eq!(panel.phase(), &PanelPhase::Live(Mode::Loopback));
        assert_eq!(panel.verification_page().map(str::to_owned), page_before);
        assert_eq!(
            panel.words().unwrap().title,
            "Finish signing in to Airtable in your browser"
        );
    }
    assert_eq!(
        section_named(
            std::slice::from_ref(&need),
            &describe,
            &vaulted.vault,
            &Titles::of_page(Some("Airtable".into()))
        )
        .rows[0]
            .name,
        "Airtable"
    );

    // A failure sentence already shown rewords with the new title too.
    vaulted.event(json!({"event": "failed", "reason": "provider_denied"}));
    assert!(
        vaulted
            .vault
            .reword_connect_server(&need, "Airtable Studio")
    );
    {
        let panel = vaulted.vault.panel().unwrap();
        assert_eq!(panel.id(), panel_id);
        assert_eq!(panel.connect(), Some(&need));
        assert_eq!(
            panel.phase(),
            &PanelPhase::Failed {
                mode: Some(Mode::Loopback),
                key_rejected: false
            }
        );
        assert_eq!(
            panel.problem(),
            Some("Airtable Studio refused the sign-in. Nothing was changed.")
        );
    }

    // A vault refusal's problem sentence rewords too, and the failed row's
    // press still starts its own sign-in (not turned down by the title).
    assert!(start_named(&mut vaulted, &need, "Airtable Studio").is_some());
    let current = vaulted.writes.last().unwrap().0;
    let reply = discovery_unusable_refusal();
    let effects = vaulted.vault.start_reply(current, Ok(&reply));
    vaulted.take(effects);
    assert_eq!(
        vaulted.vault.panel().unwrap().problem(),
        Some("Airtable Studio doesn\u{2019}t describe its sign-in in a way CortexKit can use.")
    );
    assert!(vaulted.vault.reword_connect_server(&need, "Airtable"));
    assert_eq!(
        vaulted.vault.panel().unwrap().problem(),
        Some("Airtable doesn\u{2019}t describe its sign-in in a way CortexKit can use.")
    );
    assert_eq!(
        section_named(
            std::slice::from_ref(&need),
            &describe,
            &vaulted.vault,
            &Titles::of_page(Some("Airtable".into())),
        )
        .rows[0]
            .line
            .as_deref(),
        Some("Airtable doesn\u{2019}t describe its sign-in in a way CortexKit can use.")
    );

    let retried = start_named(&mut vaulted, &need, "Airtable").expect("a fresh press still starts");
    assert_ne!(retried, current);
    let sent: Vec<&Value> = vaulted
        .writes
        .iter()
        .map(|(_, body)| body)
        .filter(|body| body["method"] == "login.start")
        .collect();
    assert_eq!(
        sent.last().unwrap()["params"]["resource"],
        json!("https://mcp.airtable.example.com/mcp")
    );
    for body in &sent {
        assert!(
            !body.to_string().contains("Airtable"),
            "no title in any request: {body}"
        );
    }
}

/// Even a caller handing `start_connect` the vault's "MCP server" (or
/// "mcp") gets a panel that names the server's host, never those words.
#[test]
fn start_connect_for_a_server_never_keeps_the_vaults_generic_name() {
    let address = "https://mcp.airtable.example.com/mcp";
    let need = server_need(Some(address));
    for given in ["MCP server", "mcp", "MCP", ""] {
        let mut vaulted = Vaulted::new();
        let id = start_named(&mut vaulted, &need, given).expect("a start");
        let reply = discovery_unusable_refusal();
        let effects = vaulted.vault.start_reply(id, Ok(&reply));
        vaulted.take(effects);
        assert_eq!(
            vaulted.vault.panel().unwrap().problem(),
            Some(
                "mcp.airtable.example.com doesn\u{2019}t describe its sign-in in a way CortexKit can use."
            ),
            "{given:?}"
        );
    }
}
