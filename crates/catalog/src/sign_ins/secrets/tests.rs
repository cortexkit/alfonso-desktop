use super::*;

#[test]
fn secrets_groups_and_search_only_inventory_metadata() {
    let sample: serde_json::Value =
        serde_json::from_str(fixture!("desktop-secrets-v1/list.result.json")).unwrap();
    let rows = secrets::decode_list(&serde_json::to_vec(&sample["reply"]).unwrap())
        .unwrap()
        .secrets;
    assert_eq!(
        groups(&rows, "  X.TEST ")
            .iter()
            .map(|(kind, _)| *kind)
            .collect::<Vec<_>>(),
        [Kind::AgentApiKey, Kind::SiteLogin]
    );
    assert_eq!(groups(&rows, "desktop-key")[0].1[0].name, "desktop-key");
    assert!(
        groups(&rows, "desktop-agent").is_empty(),
        "the holder name is not a search field"
    );
    assert_eq!(who(&rows[0], 0, false), "A Fonso may use it");
    assert_eq!(who(&rows[1], 0, false), NO_ACCESS);
    assert_eq!(who(&rows[1], 0, true), NO_ACCESS_HERE);
}

#[test]
fn secrets_home_and_mode_keep_inventory_and_delete_separate() {
    for (file, local, delete) in [
        (
            fixture!("secret-home-desktop-v1/home.confirm.json"),
            true,
            true,
        ),
        (
            fixture!("secret-home-desktop-v1/home.development.json"),
            true,
            false,
        ),
        (
            fixture!("secret-home-desktop-v1/home.off.json"),
            true,
            false,
        ),
        (
            fixture!("secret-home-desktop-v1/home.unset.single.json"),
            true,
            false,
        ),
        (
            fixture!("secret-home-desktop-v1/home.self.named.json"),
            true,
            false,
        ),
        (
            fixture!("secret-home-desktop-v1/home.remote.named.json"),
            false,
            false,
        ),
    ] {
        let sample: serde_json::Value = serde_json::from_str(file).unwrap();
        let mut state = State::default();
        state.set_home(secrets::decode_home(
            &serde_json::to_vec(&sample["reply"]).unwrap(),
        ));
        assert!(
            !state.writable(),
            "an unanswered read is not a writable inventory"
        );
        assert_eq!(state.local().is_some(), local);
        state.set_list(Ok(Listing::default()));
        assert_eq!(state.writable(), local);
        assert_eq!(state.may_delete(), delete);
    }
}

#[test]
fn secrets_explicit_fleet_home_keeps_list_on_a_previously_forwarded_computer() {
    let remote =
        br#"{"home":false,"home_member_id":"fed-computer:00000000000000000000000000000011"}"#;
    let home = r#"{"mode":"fleet","home":true,"home_member_id":null,
        "desktop_approval":{"mode":"off","device_fingerprint":null}}"#;
    let list = r#"{"mode":"fleet","catch_up":{"complete":true},"secrets":[{
        "name":"fleet-key","kind":"agent_api_key","state":"active",
        "incarnation":"0123456789abcdef0123456789abcdef","grants":[],"flow_grants":[]
    }]}"#;
    for (home, list) in [
        (home.to_owned(), list.to_owned()),
        (
            format!(r#"{{"result":{home}}}"#),
            format!(r#"{{"result":{list}}}"#),
        ),
    ] {
        let mut state = State::default();
        state.set_home(secrets::decode_home(remote));
        assert!(matches!(state.home, HomeState::Elsewhere(Some(_))));
        let list = secrets::decode_list(list.as_bytes()).unwrap();
        state.set_list(Ok(list.clone()));
        assert!(
            state.rows.is_none(),
            "a forwarded computer cannot list here"
        );

        state.set_home(secrets::decode_home(home.as_bytes()));
        assert!(state.local().unwrap().is_explicit_fleet_home());
        assert!(!state.writable(), "the fleet list has not answered yet");
        state.set_list(Ok(list));
        assert!(state.entry("fleet-key").is_some());
        assert!(state.fleet().unwrap().caught_up);
        assert!(state.writable());
        assert!(!state.may_delete(), "fleet mode is not desktop approval");
    }
}

#[test]
fn secrets_explicit_fleet_home_clears_writes_on_unreadable_replacement() {
    use serde_json::json;
    use std::time::Instant;

    fn input(gate: &mut crate::gate::Gate, now: Instant) -> Input<'_> {
        Input {
            gate,
            press: crate::gate::Press::Direct,
            now,
        }
    }

    let now = Instant::now();
    let mut gate = crate::gate::Gate::settled(now);
    let mut state = State::default();
    let home = json!({
        "home": true,
        "home_member_id": null,
        "desktop_approval": {
            "mode": "confirm",
            "device_fingerprint": "00000000000000000000000000000011",
        },
    });
    state.set_home(secrets::decode_home(&serde_json::to_vec(&home).unwrap()));
    let list = secrets::decode_list(
        br#"{"secrets":[{
            "name":"local-key","kind":"agent_api_key","state":"active",
            "incarnation":"0123456789abcdef0123456789abcdef","grants":[],"flow_grants":[]
        }]}"#,
    )
    .unwrap();
    state.set_list(Ok(list.clone()));
    let entry = state.entry("local-key").unwrap().clone();
    let expires = 1_700_000_600_000_i64;
    let statement = synthetic_delete_statement(&entry, state.local().unwrap(), expires);
    assert!(state.writable() && state.may_delete());
    assert!(
        state
            .delete_preview(&entry, input(&mut gate, now))
            .is_some()
    );
    assert!(
        state
            .delete_commit(&entry, &statement, expires - 1, input(&mut gate, now))
            .unwrap()
            .is_some()
    );

    let mut invalid_home = home;
    invalid_home["mode"] = json!(null);
    let reply = json!({"result": invalid_home});
    let result = secrets::decode_home(reply.to_string().as_bytes());
    state.set_home(result.clone());
    assert!(
        !state.writable(),
        "invalid home must replace the writable home"
    );
    assert_eq!(result, Err(Failure::Unreadable));
    assert!(matches!(state.home, HomeState::Failed(Failure::Unreadable)));
    assert!(state.local().is_none());
    assert!(state.rows.is_none());
    state.set_list(Ok(list));
    assert!(state.rows.is_none(), "a late list must not revive the home");
    assert!(!state.may_delete());
    assert!(
        state
            .delete_preview(&entry, input(&mut gate, now))
            .is_none()
    );
    assert!(
        state
            .delete_commit(&entry, &statement, expires - 1, input(&mut gate, now))
            .unwrap()
            .is_none()
    );
}

fn synthetic_delete_statement(
    entry: &Entry,
    home: &Home,
    expires: i64,
) -> secrets::DeleteStatement {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use serde_json::json;

    let statement = json!({
        "v": "ck-secret-delete-statement/v1",
        "request_id": "01HF7YAT000000000000000002",
        "request_expires_at_ms": expires,
        "member_id": "fed-computer:00000000000000000000000000000011",
        "secret": {"name": entry.name, "kind": "agent_api_key", "incarnation": entry.incarnation},
    });
    let preview = json!({
        "status": "approval_required",
        "request_id": statement["request_id"],
        "expires_at_ms": expires,
        "statement_b64url": URL_SAFE_NO_PAD.encode(statement.to_string()),
    });
    secrets::DeleteStatement::decode(preview.to_string().as_bytes(), entry, home).unwrap()
}

#[test]
fn secrets_explicit_fleet_home_cannot_commit_without_desktop_approval() {
    use serde_json::json;
    use std::time::Instant;

    let list = secrets::decode_list(
        br#"{"mode":"fleet","catch_up":{"complete":true},"secrets":[{
            "name":"local-key","kind":"agent_api_key","state":"active",
            "incarnation":"0123456789abcdef0123456789abcdef","grants":[],"flow_grants":[]
        }]}"#,
    )
    .unwrap();
    let approval =
        |mode: &str, fingerprint| Some(json!({"mode": mode, "device_fingerprint": fingerprint}));
    for (label, declaration, commit) in [
        ("missing", None, false),
        ("null declaration", Some(serde_json::Value::Null), false),
        (
            "malformed confirm",
            approval("confirm", json!("bad")),
            false,
        ),
        ("off", approval("off", serde_json::Value::Null), false),
        (
            "confirm",
            approval("confirm", json!("00000000000000000000000000000011")),
            true,
        ),
        (
            "a mode vaults no longer have",
            approval("development", json!("00000000000000000000000000000000")),
            false,
        ),
    ] {
        let mut reply = json!({"mode": "fleet", "home": true, "home_member_id": null});
        if let Some(declaration) = declaration {
            reply["desktop_approval"] = declaration;
        }
        let mut state = State::default();
        state.set_home(secrets::decode_home(reply.to_string().as_bytes()));
        state.set_list(Ok(list.clone()));
        let entry = state
            .entry("local-key")
            .expect("fleet can list the local secret");
        let expires = 1_700_000_600_000_i64;
        let statement = synthetic_delete_statement(entry, state.local().unwrap(), expires);
        let now = Instant::now();
        let mut gate = crate::gate::Gate::settled(now);
        let request = state
            .delete_commit(
                entry,
                &statement,
                expires - 1,
                Input {
                    gate: &mut gate,
                    press: crate::gate::Press::Direct,
                    now,
                },
            )
            .unwrap();
        assert_eq!(request.is_some(), commit, "fleet delete commit: {label}");
        assert_eq!(
            state.may_delete(),
            commit,
            "fleet delete availability: {label}"
        );
    }
}

#[test]
fn secrets_grants_describe_the_holder_and_not_an_expired_permission() {
    let body = br#"{"secrets":[{"name":"daily","kind":"agent_api_key","state":"active","incarnation":"0123456789abcdef0123456789abcdef","grants":[{"grant_id":"worker","scope":{"kind":"worker"},"coverage":"scope","duration":"hour","agent_id":"alfonso","expires_at_ms":2400000}],"flow_grants":[{"flow":{"flow_id":"daily-maps","version":3,"install_id":"i"},"methods":["GET"]}]}]}"#;
    let rows = secrets::decode_list(body).unwrap().secrets;
    let row = &rows[0];
    assert_eq!(who(row, 0, false), "A worker may use it");
    assert_eq!(holder(&row.grants[0], Some("Fonso")), "A worker of Fonso");
    assert_eq!(
        timing(&row.grants[0], 0),
        "For an hour · Ends in 40 min · Not used yet"
    );
    assert_eq!(who(row, 2_400_000, false), "The flow daily-maps may use it");
    assert_eq!(flow_timing(&row.flow_grants[0], 0), "Version 3 · GET only");
    assert_eq!(groups(&rows, "DAILY-MAPS")[0].1[0].name, "daily");
}

/// A secret whose computers disagree, from the vault's recorded listing,
/// on a home that keeps the secrets here.
fn conflicted_secrets() -> State {
    let home: serde_json::Value =
        serde_json::from_str(fixture!("secret-home-desktop-v1/home.confirm.json")).unwrap();
    let mut state = State::default();
    state.set_home(secrets::decode_home(
        &serde_json::to_vec(&home["reply"]).unwrap(),
    ));
    let cases: serde_json::Value =
        serde_json::from_str(fixture!("sync-conflict-listing-v1.2/cases.json")).unwrap();
    state.set_list(secrets::decode_list(
        &serde_json::to_vec(&cases["duplicates"][0]["response"]).unwrap(),
    ));
    assert!(state.writable());
    state
}

fn owner_names(owner: &str) -> Option<String> {
    match owner.chars().next()? {
        'a' => Some("Laptop".into()),
        'b' => Some("Studio".into()),
        _ => None,
    }
}

fn swapped_names(owner: &str) -> Option<String> {
    match owner.chars().next()? {
        'a' => Some("Studio".into()),
        'b' => Some("Laptop".into()),
        _ => None,
    }
}

fn studio() -> crate::wire::sync::Item {
    crate::wire::sync::Item {
        item_id: "4".repeat(32),
        version: 1,
    }
}

/// Keep pressed on the secret's chooser as `names` word it now.
fn keep_secret(
    state: &mut State,
    names: &dyn Fn(&str) -> Option<String>,
    drawn: Option<&super::super::versions::Face>,
    gate: &mut crate::gate::Gate,
) -> Option<Request> {
    let zone = crate::clock::Zone::Utc;
    let now = state.versions()?.face(names, zone);
    let drawn = drawn.cloned().unwrap_or(now);
    state.keep_version(
        names,
        zone,
        &drawn,
        Input {
            gate,
            press: crate::gate::Press::Direct,
            now: std::time::Instant::now(),
        },
    )
}

#[test]
fn a_secrets_keep_waits_for_its_answer_across_closing_and_goes_to_its_own_opening() {
    let zone = crate::clock::Zone::Utc;
    let mut gate = crate::gate::Gate::settled(std::time::Instant::now());
    let mut state = conflicted_secrets();
    assert!(state.open_versions("sync-listing-secret"));
    assert!(state.pick_version(&studio(), &owner_names, zone));
    let request = keep_secret(&mut state, &owner_names, None, &mut gate).unwrap();
    let cases: serde_json::Value =
        serde_json::from_str(fixture!("sync-conflict-listing-v1.2/cases.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&request.2).unwrap(),
        cases["resolve"][0]["request"]
    );
    // Closed and opened again while the answer is awaited: nothing more
    // can be chosen or sent.
    assert!(state.close_versions());
    assert!(state.open_versions("sync-listing-secret"));
    assert!(!state.pick_version(&studio(), &owner_names, zone));
    assert!(keep_secret(&mut state, &owner_names, None, &mut gate).is_none());
    // The first answer reads the list again and frees the later opening,
    // whose choice it leaves alone.
    let refused = serde_json::to_vec(&cases["stale_resolve"]["resolve"]["response"]).unwrap();
    assert!(state.resolve_reply(Ok(&refused)));
    let face = state.versions().unwrap().face(&owner_names, zone);
    assert_eq!(face.notice, None);
    assert!(face.can_pick);
    // The same answer again is no one's.
    assert!(!state.resolve_reply(Ok(&refused)));
    // A lost answer to the next Keep reads the list again too.
    assert!(state.pick_version(&studio(), &owner_names, zone));
    assert!(keep_secret(&mut state, &owner_names, None, &mut gate).is_some());
    assert!(state.resolve_reply(Err(&Failure::Unanswered)));
    assert!(
        keep_secret(&mut state, &owner_names, None, &mut gate).is_some(),
        "a fresh press keeps again"
    );
}

#[test]
fn a_secrets_keep_sends_nothing_once_the_names_no_longer_read_as_drawn() {
    let zone = crate::clock::Zone::Utc;
    let mut gate = crate::gate::Gate::settled(std::time::Instant::now());
    let mut state = conflicted_secrets();
    assert!(state.open_versions("sync-listing-secret"));
    assert!(state.pick_version(&studio(), &owner_names, zone));
    let drawn = state.versions().unwrap().face(&owner_names, zone);
    assert_eq!(drawn.keep, "Keep version from Studio");
    assert!(keep_secret(&mut state, &swapped_names, Some(&drawn), &mut gate).is_none());
    // Positive control: the press drawn for the names as they read now.
    assert!(keep_secret(&mut state, &swapped_names, None, &mut gate).is_some());
}

/// A delete refused because of what the secret holds names the secret and
/// says what follows: the chooser of its values when the computers hold
/// different ones, on the statement request and on the delete alike, and a
/// fresh review when the reviewed values went stale. Every other refusal,
/// `statement_outdated` among them, keeps the page's own words.
#[test]
fn a_refused_delete_names_the_secret_and_what_follows() {
    let refused = |code: &str| Failure::Refused {
        code: code.into(),
        remedy_member: None,
        key_unusable: None,
    };
    let conflict = (
        "Your computers hold different versions of github, so nothing was deleted. Choose the one to keep first.".to_owned(),
        DeleteRefused::ChooseVersion,
    );
    let changed = (
        "github changed on another computer, so nothing was deleted. Review it again.".to_owned(),
        DeleteRefused::ReadAgain,
    );
    for committed in [false, true] {
        assert_eq!(
            delete_refused("github", &refused("sync_conflict_unresolved"), committed),
            Some(conflict.clone())
        );
        assert_eq!(
            delete_refused("github", &refused("statement_outdated"), committed),
            None
        );
        assert_eq!(
            delete_refused("github", &Failure::Unanswered, committed),
            None
        );
    }
    assert_eq!(
        delete_refused("github", &Failure::SetChanged, false),
        Some(changed.clone())
    );
    assert_eq!(
        delete_refused("github", &refused("not_found"), true),
        Some(changed)
    );
    // Before the delete is reviewed, not_found is the computer's refusal.
    assert_eq!(delete_refused("github", &refused("not_found"), false), None);
    assert_eq!(
        refusal(&refused("statement_outdated")),
        crate::sign_ins::words::STATEMENT_OUTDATED
    );
}

const FIRST: &str = "Secrets are API keys, website logins and sudo passwords your Fonsos can use without ever seeing them.\n";

/// In fleet mode every computer serves its own copy, so the page names none.
/// Whether keys and logins are copied follows the sync setting, and no line
/// says every secret is on every computer: sudo passwords never sync, and
/// the person may keep any key or login here alone.
#[test]
fn the_fleet_intro_follows_the_sync_setting_and_never_says_every_secret_is_everywhere() {
    let approval = "a Fonso needs your approval before it can use one.";
    for (sync, kept) in [
        (
            Some(true),
            "API keys and site logins are copied to your other computers unless you keep them only here. A Fonso needs your approval before it can use one.".to_owned(),
        ),
        (
            Some(false),
            format!("They aren\u{2019}t copied to your other computers, and {approval}"),
        ),
        (
            None,
            format!("API keys and site logins may be copied to your other computers, and {approval}"),
        ),
    ] {
        let intro = super::intro(true, sync, "Studio");
        assert_eq!(intro, format!("{FIRST}{kept}"), "{sync:?}");
        assert!(!intro.contains("all your computers"), "{sync:?}");
    }
}

/// Forwarded with sync on, keys and logins are copied unless kept here,
/// but every use still goes through the home computer.
#[test]
fn the_forwarded_intro_with_sync_on_says_keys_and_logins_are_copied_unless_kept_here() {
    assert_eq!(
        super::intro(false, Some(true), "Studio"),
        format!(
            "{FIRST}API keys and site logins are copied to your other computers unless you keep them only here. Uses go through Studio, and a Fonso needs your approval before it can use one."
        )
    );
}

/// A row's own icon comes from the website its words name: an API key's
/// first host and a site login's first origin, never a sudo password, and
/// never a website on this computer or its network, or a plain `http` one.
#[test]
fn secrets_rows_name_the_website_their_icon_comes_from() {
    let rows = |rows: serde_json::Value| {
        secrets::decode_list(&serde_json::to_vec(&serde_json::json!({ "secrets": rows })).unwrap())
            .unwrap()
            .secrets
    };
    let row = |fields: serde_json::Value| {
        let mut row = serde_json::json!({
            "name": "n", "incarnation": "0123456789abcdef0123456789abcdef",
            "state": "active", "grants": [], "flow_grants": [],
        });
        row.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        row
    };
    let listed = rows(serde_json::json!([
        row(serde_json::json!({"kind": "agent_api_key", "host": "app.example.com"})),
        row(
            serde_json::json!({"kind": "agent_api_key", "host": "ignored.example.com",
            "rules": [{"host": "api.example.com"}, {"host": "other.example.com"}]})
        ),
        row(serde_json::json!({"kind": "site_login", "origin": "https://www.example.org"})),
        row(
            serde_json::json!({"kind": "site_login", "origin": "https://ignored.example.com",
            "origins": ["https://accounts.example.org/login", "https://b.example.org"]})
        ),
        row(serde_json::json!({"kind": "site_login", "origin": "http://www.example.com"})),
        row(serde_json::json!({"kind": "agent_api_key", "host": "192.0.2.20"})),
        row(serde_json::json!({"kind": "agent_api_key", "host": "printer.local"})),
        row(serde_json::json!({"kind": "agent_api_key"})),
        row(serde_json::json!({"kind": "local_program", "targets": [{"user": "root"}]})),
    ]));
    assert_eq!(
        listed.iter().map(website).collect::<Vec<_>>(),
        [
            Some("app.example.com".to_owned()),
            Some("api.example.com".into()),
            Some("www.example.org".into()),
            Some("accounts.example.org".into()),
            None,
            None,
            None,
            None,
            None,
        ]
    );
}

#[test]
fn the_forwarded_intro_with_sync_off_says_they_stay_on_the_home() {
    assert_eq!(
        super::intro(false, Some(false), "Studio"),
        format!(
            "{FIRST}They\u{2019}re kept on Studio, and a Fonso needs your approval before it can use one."
        )
    );
}

/// Before the setting is read, or when it can't be, the page claims neither.
#[test]
fn the_forwarded_intro_with_sync_unknown_says_they_may_be_copied() {
    assert_eq!(
        super::intro(false, None, "Studio"),
        format!(
            "{FIRST}They\u{2019}re kept on Studio and may be copied to your other computers. A Fonso needs your approval before it can use one."
        )
    );
}

#[test]
fn the_secrets_sync_setting_is_read_only_as_true_or_false() {
    use crate::sign_ins::secrets::sync_setting;
    assert_eq!(sync_setting(br#"{"secrets_sync":true}"#), Some(true));
    assert_eq!(
        sync_setting(br#"{"secrets_sync":false,"other":1}"#),
        Some(false)
    );
    assert_eq!(sync_setting(br#"{"secrets_sync":"true"}"#), None);
    assert_eq!(sync_setting(br#"{"secrets_sync":null}"#), None);
    assert_eq!(sync_setting(b"null"), None);
    assert_eq!(sync_setting(b"not json"), None);
}

/// The vault's default is on: settings in effect without the value mean
/// keys and logins are copied, not that the setting is unknown.
#[test]
fn the_secrets_sync_setting_absent_from_the_vault_settings_means_on() {
    use crate::sign_ins::secrets::sync_setting;
    assert_eq!(sync_setting(br#"{"other":true}"#), Some(true));
    assert_eq!(sync_setting(b"{}"), Some(true));
}

/// Two places that differ only in the port are two places in the list, the
/// search finds a key by its port, and no website's icon stands for what
/// answers at another port.
#[test]
fn a_keys_places_show_and_are_found_with_their_ports() {
    let row = |name: &str, scope: serde_json::Value| {
        let mut row = serde_json::json!({
            "name": name, "kind": "agent_api_key", "state": "active",
            "incarnation": "0123456789abcdef0123456789abcdef",
            "grants": [], "flow_grants": [],
        });
        row.as_object_mut()
            .unwrap()
            .extend(scope.as_object().unwrap().clone());
        row
    };
    let sample = serde_json::json!({"secrets": [
        row(
            "both",
            serde_json::json!({"rules": [
                {"host": "nas.home.example", "path_prefix": "/v1", "port": 80},
                {"host": "nas.home.example", "path_prefix": "/v1"},
                {"host": "nas.home.example", "path_prefix": "/v1", "port": 8443},
            ]})
        ),
        row(
            "six",
            serde_json::json!({"host": "2001:db8::1", "path_prefix": "", "port": 8443})
        ),
        row(
            "other",
            serde_json::json!({"host": "app.example.com", "path_prefix": "/a", "port": 9000})
        ),
    ]});
    let listed = secrets::decode_list(&serde_json::to_vec(&sample).unwrap())
        .unwrap()
        .secrets;
    assert_eq!(
        listed.iter().map(destinations).collect::<Vec<_>>(),
        [
            "Used on nas.home.example:80/v1 · nas.home.example/v1 · nas.home.example:8443/v1",
            "Used on [2001:db8::1]:8443",
            "Used on app.example.com:9000/a",
        ]
    );
    let found = |typed: &str| -> Vec<String> {
        groups(&listed, typed)
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .map(|row| row.name.clone())
            .collect()
    };
    assert_eq!(found(":8443"), ["both", "six"]);
    assert_eq!(found("app.example.com:9000/a"), ["other"]);
    assert_eq!(website(&listed[2]), None);
}

/// The two states the vault's recordings give a key for a port or an IP
/// address, in words, with every computer named that can be.
#[test]
fn a_key_that_is_not_everywhere_or_not_allowed_says_so() {
    let cases: serde_json::Value =
        serde_json::from_str(fixture!("secret-rule-port-vault-v1/list.json")).unwrap();
    let entry = |case: usize| {
        let reply = serde_json::to_vec(&cases[case]["reply"]).unwrap();
        secrets::decode_list(&reply).unwrap().secrets.remove(0)
    };
    let name = |member: &str| match member.strip_prefix("fed-computer:")? {
        "33333333333333333333333333333333" => Some("studio".to_owned()),
        "44444444444444444444444444444444" => Some("laptop".to_owned()),
        _ => None,
    };
    assert_eq!(state_line(&entry(0), &name), None);

    let mut waiting = entry(2);
    let mut says = |more: &[&str]| {
        waiting.waiting_computers.truncate(1);
        waiting
            .waiting_computers
            .extend(more.iter().map(|id| format!("fed-computer:{id}")));
        let line = state_line(&waiting, &name).unwrap();
        assert!(!line.warns);
        line.words
    };
    assert_eq!(
        says(&[]),
        "Not on studio yet: CortexKit there needs an update."
    );
    assert_eq!(
        says(&["44444444444444444444444444444444"]),
        "Not on studio and laptop yet: CortexKit there needs an update."
    );
    assert_eq!(
        says(&["44444444444444444444444444444444", "5", "6"]),
        "Not on studio, laptop and 2 computers that aren’t paired here yet: CortexKit there needs an update."
    );

    let refused = entry(3);
    let line = state_line(&refused, &name).unwrap();
    assert_eq!(
        line.words,
        "This key can’t be used: its address isn’t allowed any more. Delete it and save it again."
    );
    assert!(line.warns);
    assert_eq!(
        State::default().summary(&refused, 0, false),
        None,
        "its row doesn't also say that it can't be read"
    );
}
