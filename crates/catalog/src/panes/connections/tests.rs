use serde_json::{Value, json};

use super::*;
use crate::wire::connections::{Bot, Connection, decode_overview};

const OVERVIEW: &[u8] =
    include_bytes!("../../../../../fixtures/connections-app-v1.4/overview.json");

fn sample() -> Overview {
    decode_overview(OVERVIEW).unwrap()
}

fn connection(plugin: Option<&str>, credential: Option<&str>, state: Health) -> Connection {
    Connection {
        connection_id: format!("{plugin:?}-{credential:?}-{state:?}"),
        name: None,
        account: None,
        credential: credential.map(str::to_owned),
        plugin: plugin.map(str::to_owned),
        url: None,
        origin: None,
        kind: None,
        server_digest: None,
        server: None,
        command: None,
        args: Vec::new(),
        enabled_for: None,
        tools: None,
        start_error: None,
        purpose: None,
        env_var: None,
        missing_scopes: Vec::new(),
        missing_access: Vec::new(),
        ask_for_access: None,
        needs_access: None,
        change: None,
        problem: None,
        state,
    }
}

fn overview(connections: Vec<Connection>) -> Overview {
    Overview {
        connections_complete: true,
        digest: "sha256:test".into(),
        connections,
        not_added: Vec::new(),
        bots: Vec::new(),
        search: Vec::new(),
    }
}

fn search_with(used: Option<u64>, limit: Option<u64>) -> Search {
    let mut row: Value = serde_json::from_slice::<Value>(OVERVIEW).unwrap()["search"][1].clone();
    row["used_this_month"] = json!(used);
    row["monthly_limit"] = json!(limit);
    // 1 Jan 2027, midnight UTC.
    row["month_starts_again_ms"] = json!(1_798_761_600_000_i64);
    serde_json::from_value(row).unwrap()
}

#[test]
fn every_state_shows_its_words_and_pending_or_unknown_show_nothing() {
    use Health::*;
    let shown = |health| Shown::of(health).and_then(Shown::row_words);
    assert_eq!(Shown::of(Active), Some(Shown::Working));
    assert_eq!(shown(Active), None, "a working row carries no mark");
    assert_eq!(shown(AuthRequired), Some("Needs a sign-in"));
    assert_eq!(shown(Degraded), Some("Not working right now"));
    assert_eq!(shown(Revoked), Some("Switched off"));
    assert_eq!(shown(Disabled), Some("Switched off"));
    assert_eq!(Shown::of(Pending), None);
    assert_eq!(Shown::of(Unknown), None);
    assert!(Shown::NeedsSignIn.warns() && Shown::NotWorking.warns());
    assert!(!Shown::SwitchedOff.warns() && !Shown::Working.warns());
}

#[test]
fn a_plugin_matches_only_the_connection_naming_its_package() {
    let overview = overview(vec![
        connection(
            Some("@cortexkit/plugin-notion"),
            Some("oauth:notion"),
            Health::AuthRequired,
        ),
        connection(
            Some("@cortexkit/plugin-linear"),
            Some("oauth:linear"),
            Health::Degraded,
        ),
        connection(None, Some("oauth:gmail"), Health::Active),
    ]);
    assert_eq!(
        plugin(&overview, "@cortexkit/plugin-linear"),
        Some(Matched {
            connection: &overview.connections[1],
            shown: Shown::NotWorking,
            credential: Some("oauth:linear"),
            url: None,
            lacking: None,
            problem: None,
        })
    );
    assert_eq!(
        plugin(&overview, "@cortexkit/plugin-notion").map(|m| m.shown),
        Some(Shown::NeedsSignIn)
    );
    assert_eq!(plugin(&overview, "@cortexkit/plugin-gmail"), None);
    assert_eq!(plugin(&overview, "@cortexkit/plugin-linear-extra"), None);
}

/// A company's network can stand between this computer and the service. Then
/// its section says so in Service Connections' words, and offers no sign-in,
/// which wouldn't help.
#[test]
fn a_service_behind_a_proxy_that_fails_says_what_to_do() {
    let overview = decode_overview(fixture_bytes!(
        "plexus-0.1.23-pretag/reasons-v1/overview-certificate.json"
    ))
    .unwrap();
    let shown = |package| {
        let matched = plugin(&overview, package).unwrap();
        assert_eq!(matched.shown, Shown::NotWorking);
        section(matched.shown, package, KeyFacts::default(), matched.problem)
    };
    let linear = shown("@cortexkit/plugin-linear");
    assert_eq!(
        linear.headline,
        "The proxy that this computer is set to use doesn't answer. Check its address in the \
         network settings, or ask whoever runs your network."
    );
    assert_eq!((linear.tone, linear.button), (Tone::Warn, None));
    assert!(
        shown("@cortexkit/plugin-mcp")
            .headline
            .starts_with("The certificate")
    );
    // Any other degraded row, and a cause left over on one that works.
    let rows = overview.connections.iter();
    let exa = rows.clone().find(|row| row.connection_id == "exa").unwrap();
    assert_eq!((exa.state, problem(exa)), (Health::Degraded, None));
    let mut works = rows
        .clone()
        .find(|row| row.problem.is_some())
        .unwrap()
        .clone();
    works.state = Health::Active;
    assert_eq!(problem(&works), None);
}

#[test]
fn a_key_matches_only_the_connections_using_its_vault_row() {
    let overview = overview(vec![
        connection(None, Some("apikey:brave:work"), Health::Active),
        connection(None, Some("apikey:brave"), Health::AuthRequired),
        connection(None, None, Health::Degraded),
    ]);
    assert_eq!(key(&overview, "apikey:brave:work"), Some(Shown::Working));
    assert_eq!(key(&overview, "apikey:brave"), Some(Shown::NeedsSignIn));
    assert_eq!(key(&overview, "apikey:exa"), None);
}

#[test]
fn the_sample_matches_the_linear_plugin_and_the_brave_key() {
    let overview = sample();
    assert_eq!(
        plugin(&overview, "@cortexkit/plugin-linear"),
        Some(Matched {
            connection: overview
                .connections
                .iter()
                .find(|row| row.plugin.as_deref() == Some("@cortexkit/plugin-linear"))
                .unwrap(),
            shown: Shown::Working,
            credential: None,
            url: None,
            lacking: None,
            problem: None,
        })
    );
    assert_eq!(key(&overview, "apikey:brave:work"), Some(Shown::Working));
    assert_eq!(
        search(&overview, "apikey:brave:work").map(|s| s.provider.as_str()),
        Some("brave")
    );
    assert_eq!(search(&overview, "apikey:openai"), None);
}

#[test]
fn of_several_connections_the_most_urgent_shows_and_unknown_ones_are_passed_over() {
    let overview = overview(vec![
        connection(Some("@a/p"), Some("k1"), Health::Unknown),
        connection(Some("@a/p"), Some("k2"), Health::Active),
        connection(Some("@a/p"), Some("k3"), Health::Disabled),
        connection(Some("@a/p"), Some("k4"), Health::AuthRequired),
        connection(Some("@a/p"), Some("k5"), Health::Degraded),
        connection(Some("@a/p"), Some("k6"), Health::AuthRequired),
    ]);
    assert_eq!(
        plugin(&overview, "@a/p"),
        Some(Matched {
            connection: &overview.connections[3],
            shown: Shown::NeedsSignIn,
            credential: Some("k4"),
            url: None,
            lacking: None,
            problem: None,
        })
    );
    let pending = self::overview(vec![
        connection(Some("@a/p"), Some("k1"), Health::Pending),
        connection(Some("@a/p"), Some("k2"), Health::Unknown),
    ]);
    assert_eq!(plugin(&pending, "@a/p"), None);
}

#[test]
fn a_search_keys_connection_naming_no_credential_is_matched_through_its_id() {
    let overview = sample();
    // Exa's connection names no credential; Exa's search provider names it
    // as its connection, with Exa's key.
    assert_eq!(key(&overview, "apikey:exa"), Some(Shown::NotWorking));
    // Kagi's search provider names no connection.
    assert_eq!(key(&overview, "apikey:kagi"), None);
}

#[test]
fn a_connection_naming_its_own_credential_is_matched_by_it_alone() {
    let mut overview = overview(vec![Connection {
        connection_id: "brave".into(),
        name: None,
        account: None,
        credential: Some("apikey:brave:other".into()),
        plugin: None,
        url: None,
        origin: None,
        kind: None,
        server_digest: None,
        server: None,
        command: None,
        args: Vec::new(),
        enabled_for: None,
        tools: None,
        start_error: None,
        purpose: None,
        env_var: None,
        missing_scopes: Vec::new(),
        missing_access: Vec::new(),
        ask_for_access: None,
        needs_access: None,
        change: None,
        problem: None,
        state: Health::AuthRequired,
    }]);
    // Brave's search provider names the connection, under another key.
    overview.search = vec![search_with(Some(1), None)];
    assert_eq!(overview.search[0].connection_id.as_deref(), Some("brave"));
    assert_eq!(key(&overview, "apikey:brave:work"), None);
    assert_eq!(
        key(&overview, "apikey:brave:other"),
        Some(Shown::NeedsSignIn)
    );
}

#[test]
fn the_sections_have_their_titles_and_order() {
    let linear = KeyFacts {
        name: Some("Linear"),
        account: Some("ada@example.com"),
        opens_browser: true,
    };
    assert_eq!(
        section(Shown::Working, "Linear", linear, None),
        Section {
            headline: "Working".into(),
            tone: Tone::Ok,
            before: None,
            button: None,
            after: Some("Signed in as ada@example.com.".into()),
        }
    );
    assert_eq!(
        section(Shown::NeedsSignIn, "Linear", linear, None),
        Section {
            headline: "Linear needs a sign-in. Until then, Fonsos can’t use it.".into(),
            tone: Tone::Warn,
            before: None,
            button: Some(true),
            after: Some(
                "Choose where to open Linear\u{2019}s sign-in link. It was signed in as ada@example.com."
                    .into()
            ),
        }
    );
    let off = section(Shown::SwitchedOff, "Linear", linear, None);
    assert_eq!(
        (off.headline.as_str(), off.tone, off.button),
        ("Switched off", Tone::Quiet, None)
    );
}

#[test]
fn a_failed_check_without_a_reason_neither_claims_contact_nor_offers_sign_in() {
    assert_eq!(
        section(Shown::NotWorking, "Notion", KeyFacts::default(), None),
        Section {
            headline:
                "Notion can’t be reached, or its last check failed. It’s checked again by itself."
                    .into(),
            tone: Tone::Warn,
            before: None,
            button: None,
            after: None,
        }
    );
}

#[test]
fn a_connection_that_never_had_a_sign_in_names_the_service_and_offers_sign_in() {
    let none = KeyFacts::default();
    let signin = section(Shown::NeedsSignIn, "Linear", none, None);
    assert_eq!(
        signin.headline,
        "Linear needs a sign-in. Until then, Fonsos can’t use it."
    );
    assert_eq!(signin.button, Some(true));
    assert_eq!(signin.after, None);
    assert_eq!(section(Shown::Working, "Linear", none, None).after, None);
    // A key, not an account, opens Sign-ins & keys: no browser sentence.
    let key = KeyFacts {
        name: Some("Linear"),
        account: None,
        opens_browser: false,
    };
    assert_eq!(section(Shown::NeedsSignIn, "Linear", key, None).after, None);
}

fn bot(enabled: bool, proved: Option<i64>, repositories: &[&str]) -> Bot {
    Bot {
        agent_id: "agent-1".into(),
        app: "example-clio".into(),
        credential: Some("github_app:example-clio".into()),
        enabled,
        proved_at_ms: proved,
        repositories: repositories.iter().map(|r| (*r).to_owned()).collect(),
    }
}

#[test]
fn a_bot_row_names_its_alfonso_and_counts_its_repositories() {
    let on = bot(true, Some(0), &["a/b", "a/c", "a/d"]);
    assert_eq!(
        bot_face(&on, Some("Clio")),
        BotFace {
            title: "example-clio".into(),
            sub: "GitHub bot for Clio".into(),
            count: "3 repositories".into(),
            working: true,
        }
    );
    let off = bot(false, Some(0), &["a/b"]);
    let face = bot_face(&off, Some("Alma"));
    assert_eq!(face.sub, "GitHub bot for Alma \u{b7} Off");
    assert_eq!(face.count, "1 repository");
    assert!(!face.working);
    let unproved = bot(true, None, &[]);
    let face = bot_face(&unproved, None);
    assert_eq!(face.sub, "GitHub bot");
    assert_eq!(face.count, "0 repositories");
    assert!(!face.working, "never proved to work: no green mark");
}

#[test]
fn an_opened_bot_says_whether_it_works_and_when_that_was_checked() {
    let hour = 3_600_000;
    // Eight in the evening.
    let now = (100 * 24 + 20) * hour;
    assert_eq!(
        bot_status(&bot(true, Some(now - 2 * hour), &[]), now, Zone::Utc),
        "Working \u{b7} checked 2 hours ago"
    );
    assert_eq!(
        bot_status(&bot(true, Some(now - hour), &[]), now, Zone::Utc),
        "Working \u{b7} checked 1 hour ago"
    );
    assert_eq!(
        bot_status(&bot(true, Some(now - 5 * 60_000), &[]), now, Zone::Utc),
        "Working \u{b7} checked 5 minutes ago"
    );
    assert_eq!(
        bot_status(&bot(true, Some(now - 10_000), &[]), now, Zone::Utc),
        "Working \u{b7} checked just now"
    );
    assert_eq!(
        bot_status(&bot(true, Some(now - 30 * hour), &[]), now, Zone::Utc),
        "Working \u{b7} checked yesterday"
    );
    // The night before the last one is two days ago, not yesterday.
    assert_eq!(
        bot_status(&bot(true, Some(now - 45 * hour), &[]), now, Zone::Utc),
        "Working \u{b7} checked 2 days ago"
    );
    assert_eq!(
        bot_status(&bot(true, Some(now - 72 * hour), &[]), now, Zone::Utc),
        "Working \u{b7} checked 3 days ago"
    );
    assert_eq!(
        bot_status(&bot(true, None, &[]), now, Zone::Utc),
        "Not checked yet"
    );
    assert_eq!(
        bot_status(&bot(false, Some(now), &[]), now, Zone::Utc),
        "Off"
    );
    assert_eq!(repositories(&bot(true, None, &[])), ["None"]);
    assert_eq!(
        repositories(&bot(true, None, &["a/b", "c/d"])),
        ["a/b", "c/d"]
    );
    assert_eq!(
        bot_note(Some("Clio")),
        "Clio opens pull requests and comments as this bot. Changing its repositories isn\u{2019}t in the app yet."
    );
    assert!(bot_note(None).starts_with("Its Fonso opens"));
}

/// The count that a limit is held against is this computer's own, so the
/// limit doesn't stop the same key on another computer.
#[test]
fn a_monthly_limit_is_said_to_count_on_this_computer() {
    assert!(
        SEARCH_NOTE
            .ends_with("A limit stops this one on this computer at that count until the 1st.")
    );
}

#[test]
fn a_search_key_shows_its_searches_this_month() {
    assert_eq!(
        search_row(&search_with(Some(214), None)).as_deref(),
        Some("214 searches this month")
    );
    assert_eq!(
        search_row(&search_with(Some(1), None)).as_deref(),
        Some("1 search this month")
    );
    assert_eq!(
        search_row(&search_with(Some(640), Some(1000))).as_deref(),
        Some("640 of 1,000 this month")
    );
    assert_eq!(
        search_row(&search_with(None, None)),
        None,
        "absent is not 0"
    );
    assert_eq!(
        search_fact(&search_with(Some(214), None)),
        "214 this month \u{b7} no monthly limit"
    );
    assert_eq!(
        search_fact(&search_with(Some(640), Some(1000))),
        "640 of 1,000 this month \u{b7} starts again on 1 Jan"
    );
    assert_eq!(
        search_fact(&search_with(None, None)),
        "\u{2014} this month \u{b7} no monthly limit"
    );
    assert_eq!(limit_button(&search_with(Some(1), None)), SET_LIMIT);
    assert_eq!(limit_button(&search_with(Some(1), Some(5))), CHANGE_LIMIT);
    // The sample's own provider: a limit of 100, one search, February next.
    let sample = sample();
    let brave = search(&sample, "apikey:brave:work").unwrap();
    assert_eq!(search_row(brave).as_deref(), Some("1 of 100 this month"));
    assert_eq!(
        search_fact(brave),
        "1 of 100 this month \u{b7} starts again on 1 Feb"
    );
}

#[test]
fn a_limit_is_a_whole_number_of_searches() {
    assert_eq!(parse_limit("1000"), Some(1000));
    assert_eq!(parse_limit(" 1,000 "), Some(1000));
    assert_eq!(parse_limit("2,500"), Some(2500));
    assert_eq!(parse_limit("2\u{202f}500"), Some(2500));
    assert_eq!(parse_limit("2_500"), Some(2500));
    assert_eq!(parse_limit("1"), Some(1));
    assert_eq!(parse_limit("10,000,000"), Some(10_000_000));
    for outside in ["0", "000", "10,000,001", "9007199254740991"] {
        assert_eq!(parse_limit(outside), None, "{outside}");
    }
    for text in [
        "",
        " ",
        "ten",
        "-5",
        "1.5",
        "1e3",
        "9007199254740992",
        "2,5",
        "0,350",
        "2,",
        "1,2,3",
        "1,23,456",
        "1.234,5",
    ] {
        assert_eq!(parse_limit(text), None, "{text:?}");
    }
}

#[test]
fn each_limit_is_its_own_operation() {
    let a = limit_operation("brave", Some(1000));
    assert_eq!(a.kind, "search.set_monthly_limit");
    assert_ne!(a, limit_operation("brave", Some(100)));
    assert_ne!(a, limit_operation("exa", Some(1000)));
    assert_ne!(
        limit_operation("brave", None),
        limit_operation("brave", Some(0))
    );
}

#[test]
fn one_form_sends_one_write_at_a_time_and_closes_when_it_changed() {
    let mut form = LimitForm::new("apikey:brave", &search_with(Some(3), None));
    assert!(!form.had_limit);
    assert!(form.send(1, Some(1000)));
    assert!(!form.send(2, Some(1000)), "a second press while one is out");
    // An answer to a write the form didn't send changes nothing.
    assert!(!form.answered(
        2,
        &Ok(LimitSet {
            previous: None,
            limit: Some(1000)
        })
    ));
    assert!(form.sending());
    assert!(form.answered(
        1,
        &Ok(LimitSet {
            previous: None,
            limit: Some(1000)
        })
    ));
}

#[test]
fn a_refused_write_stays_open_with_its_words_and_can_be_pressed_again() {
    let mut form = LimitForm::new("apikey:brave", &search_with(Some(3), Some(5)));
    assert!(form.had_limit);
    assert!(form.send(1, None));
    assert!(!form.answered(1, &Err(LimitRefusal::StoreFailure)));
    assert_eq!(
        form.refusal(),
        Some(
            "Service Connections couldn\u{2019}t save the limit, so nothing changed. You can try again."
        )
    );
    assert!(form.send(2, None));
    assert_eq!(form.refusal(), None);
}

#[test]
fn every_refusal_reads_in_plain_words() {
    assert_eq!(
        refusal_words(&LimitRefusal::CallerNotAllowed),
        "This app can\u{2019}t change the limit."
    );
    assert_eq!(
        refusal_words(&LimitRefusal::InvalidRequest),
        "Enter a whole number from 1 to 10,000,000."
    );
    assert_eq!(
        refusal_words(&LimitRefusal::UnknownProvider),
        "Service Connections no longer knows this search provider."
    );
    assert_eq!(
        refusal_words(&LimitRefusal::Unreached),
        "Service Connections can\u{2019}t be reached right now, so nothing changed."
    );
    assert_eq!(
        refusal_words(&LimitRefusal::Unknown),
        "The limit may or may not have changed. The line above shows what Service Connections has now."
    );
}

#[test]
fn every_frame_reads_again_even_one_repeating_the_digest() {
    let mut follow = Follow::default();
    assert!(follow.read(), "the page came into sight");
    assert!(!follow.answered(Some("sha256:a")));
    assert_eq!(follow.held(), Some("sha256:a"));
    // A connection changed: a new digest.
    assert!(follow.frame("sha256:b"));
    assert!(!follow.answered(Some("sha256:b")));
    // A search count changed: the digest leaves counts out, so it repeats.
    assert!(follow.frame("sha256:b"));
    assert!(follow.reading());
    assert!(!follow.answered(Some("sha256:b")));
    assert!(!follow.reading());
}

#[test]
fn frames_while_a_read_is_out_bring_exactly_one_more() {
    let mut follow = Follow::default();
    assert!(follow.read());
    assert!(!follow.frame("sha256:b"));
    assert!(!follow.frame("sha256:c"));
    assert!(follow.answered(Some("sha256:a")), "one more read follows");
    assert!(!follow.answered(Some("sha256:c")), "and only one");
    // A failed read keeps the digest held.
    assert!(follow.read());
    assert!(!follow.answered(None));
    assert_eq!(follow.held(), Some("sha256:c"));
}

#[test]
fn a_provider_listed_as_not_connected_names_no_key_even_with_a_limit() {
    let overview = sample();
    // The sample's Kagi provider is not connected, names a key and keeps a
    // limit of 10 with no searches.
    let kagi = &overview.search[2];
    assert_eq!(
        (
            kagi.connected,
            kagi.credential.as_deref(),
            kagi.monthly_limit
        ),
        (Some(false), Some("apikey:kagi"), Some(10))
    );
    assert_eq!(search(&overview, "apikey:kagi"), None);
    assert_eq!(key(&overview, "apikey:kagi"), None);
    assert_eq!(summary_rows(&overview, ["apikey:kagi"]), [] as [&str; 0]);
    // An unlimited provider still reports use. An explicit zero and an
    // absent count mean different things.
    let exa = search(&overview, "apikey:exa").unwrap();
    assert_eq!(exa.used_this_month, Some(1));
    assert_eq!(search_row(exa).as_deref(), Some("1 search this month"));
    assert_eq!(
        search_row(&search_with(Some(0), None)).as_deref(),
        Some("0 searches this month")
    );
    assert_eq!(search_row(&search_with(None, None)), None);
    assert!(search_fact(&search_with(None, None)).starts_with("\u{2014} this month"));
    // An overview from before the field leaves it out, and still matches.
    let mut body: Value = serde_json::from_slice(OVERVIEW).unwrap();
    for one in body["search"].as_array_mut().unwrap() {
        one.as_object_mut().unwrap().remove("connected");
    }
    let older = decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(
        search(&older, "apikey:kagi").map(|s| s.provider.as_str()),
        Some("kagi")
    );
}

#[test]
fn a_providers_count_shared_by_two_keys_shows_once_and_is_never_added_up() {
    // Synthetic: Service Connections connects Brave to two of the vault's
    // keys and sends the provider's total and limit on both listings.
    let mut body: Value = serde_json::from_slice(OVERVIEW).unwrap();
    let mut second = body["search"][1].clone();
    second["credential"] = json!("apikey:brave:personal");
    body["search"].as_array_mut().unwrap().push(second);
    let overview = decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap();
    let work = search(&overview, "apikey:brave:work").unwrap();
    let personal = search(&overview, "apikey:brave:personal").unwrap();
    assert_eq!(search_row(work), search_row(personal));
    assert_eq!(search_row(work).as_deref(), Some("1 of 100 this month"));
    assert_eq!(provider_keys(&overview, work), 2);
    assert_eq!(
        provider_keys(&overview, search(&overview, "apikey:exa").unwrap()),
        1
    );
    // The not-connected Kagi listing is no key of its provider.
    let mut kagi = overview.search[2].clone();
    kagi.connected = Some(true);
    assert_eq!(provider_keys(&overview, &kagi), 0);
    // Whichever Brave key the list shows first carries the count.
    assert_eq!(
        summary_rows(
            &overview,
            ["apikey:brave:personal", "apikey:exa", "apikey:brave:work"]
        ),
        ["apikey:brave:personal", "apikey:exa"]
    );
    assert_eq!(
        summary_rows(&overview, ["apikey:brave:work", "apikey:brave:personal"]),
        ["apikey:brave:work"]
    );
    assert_eq!(
        covers_all("Brave Search"),
        "This count and limit cover all Brave Search accounts."
    );
}

/// A program in the settings of the adapter that runs local servers, which
/// no connection uses yet (`state: "not_added"`), is no connection: no page
/// shows health, a sign-in or an added server for it, and the added local
/// program beside it reads as it does without it.
#[test]
fn a_not_added_local_server_is_no_connection_on_any_page() {
    use crate::wire::connections::overview_and_targets;
    let bytes = fixture_bytes!("connections-local-mcp-v1.6/overview.json");
    let (overview, targets) = overview_and_targets(Ok(bytes.to_vec())).unwrap();
    let mut body: Value = serde_json::from_slice(bytes).unwrap();
    let rows = body["connections"].as_array_mut().unwrap();
    assert_eq!(rows[1]["state"], "not_added");
    rows.truncate(1);
    let (without, without_targets) =
        overview_and_targets(Ok(serde_json::to_vec(&body).unwrap())).unwrap();

    assert_eq!(overview.connections, without.connections);
    let files = plugin(&overview, "@local/plugin-acme-files");
    assert_eq!(files, plugin(&without, "@local/plugin-acme-files"));
    assert_eq!(files.map(|m| m.shown), Some(Shown::Working));
    assert_eq!(plugin(&overview, "@local/plugin-acme-notes"), None);
    assert!(
        overview
            .connections
            .iter()
            .all(|row| !row.connection_id.is_empty() && row.added())
    );
    // Catalog's list of servers added by their address lists neither: the
    // added local program has no address, and the other is no connection.
    let ids = |overview, targets| {
        added::matching(overview, targets, "")
            .iter()
            .map(|server| server.id().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&overview, &targets), [] as [String; 0]);
    assert_eq!(ids(&without, &without_targets), [] as [String; 0]);
    assert!(added::find(&overview, &targets, "").is_none());
}

/// Only a plugin's own row and page say that a sign-in lacks permissions,
/// and only where the service is one whose sign-in can get more.
#[test]
fn a_working_plugin_whose_sign_in_lacks_permissions_says_so() {
    let gmail = "@cortexkit/plugin-gmail";
    let missing = vec!["https://www.googleapis.com/auth/gmail.modify".to_owned()];
    let with = |credential: Option<&str>, state| {
        overview(vec![Connection {
            missing_scopes: missing.clone(),
            ..connection(Some(gmail), credential, state)
        }])
    };
    for (credential, at, words) in [
        (
            "oauth:google-workspace",
            At::Google,
            "Needs permission at Google",
        ),
        (
            "oauth:google-workspace:work",
            At::Google,
            "Needs permission at Google",
        ),
        ("oauth:slack", At::Slack, "Needs permission at Slack"),
    ] {
        let overview = with(Some(credential), Health::Active);
        let matched = plugin(&overview, gmail).unwrap();
        assert_eq!(matched.shown, Shown::NeedsPermission(at));
        assert_eq!(matched.lacking.unwrap().missing_scopes, missing);
        assert_eq!(matched.credential, Some(credential));
        assert_eq!(matched.shown.row_words(), Some(words));
        assert!(matched.shown.warns() && matched.shown.works());
        assert_eq!(key(&overview, credential), Some(Shown::Working));
        assert_eq!(
            section(
                matched.shown,
                "Gmail",
                KeyFacts {
                    name: Some("Google Workspace"),
                    account: Some("ada@example.com"),
                    opens_browser: true,
                },
                matched.problem,
            ),
            Section {
                headline: words.into(),
                tone: Tone::Warn,
                before: None,
                button: Some(true),
                after: Some("Signed in as ada@example.com.".into()),
            }
        );
        assert_eq!(matched.shown.button(), "Add permission");
    }
    for credential in [
        None,
        Some("oauth:linear"),
        Some("oauth:google-workspace-two"),
    ] {
        let overview = with(credential, Health::Active);
        let matched = plugin(&overview, gmail).unwrap();
        assert_eq!(matched.shown, Shown::Working, "{credential:?}");
        assert!(matched.lacking.is_none());
    }
    // A connection that needs more than permissions says that instead.
    let refused = with(Some("oauth:google-workspace"), Health::AuthRequired);
    let matched = plugin(&refused, gmail).unwrap();
    assert_eq!(matched.shown, Shown::NeedsSignIn);
    assert_eq!(matched.shown.button(), SIGN_IN_AGAIN);
    assert!(matched.lacking.is_none());
}

/// Calendar and Gmail use one sign-in, made for Calendar. Only Gmail says
/// that it lacks permissions, until the overview read after they were added.
#[test]
fn the_recorded_plugin_needs_permission_until_it_was_added() {
    let shown = |overview: &Overview| {
        [
            "@cortexkit/plugin-google-calendar",
            "@cortexkit/plugin-google-gmail",
        ]
        .map(|package| plugin(overview, package).unwrap().shown)
    };
    let lacking = decode_overview(fixture_bytes!(
        "connections-missing-scopes-v1/overview.json"
    ))
    .unwrap();
    assert_eq!(
        shown(&lacking),
        [Shown::Working, Shown::NeedsPermission(At::Google)]
    );
    assert_eq!(
        key(&lacking, "oauth:google-workspace"),
        Some(Shown::Working)
    );
    let after: Value = serde_json::from_slice(fixture_bytes!(
        "connections-missing-scopes-v1/watch-permission-added.json"
    ))
    .unwrap();
    let after = decode_overview(&serde_json::to_vec(&after["overview"]).unwrap()).unwrap();
    assert_eq!(shown(&after), [Shown::Working, Shown::Working]);
}
