use super::*;
use crate::panes::connections::BotFace;
use crate::wire::connectors::{Gateway, GatewayAuth, Kind, Scheme, State, Status};

fn row(id: &str, name: &str, category: &str, kind: Kind, state: State) -> Connector {
    Connector {
        id: id.into(),
        incarnation: "1".into(),
        kind,
        name: name.into(),
        category: Some(category.into()),
        label: None,
        added_at_ms: None,
        status: Status { state },
        setup: vec![],
        permissions: vec![],
        scopes: None,
        identity: None,
        account_id: None,
        plan: None,
        condition: None,
        groups: vec![],
        home_computer: None,
        fusiform_provider_id: None,
        provider: None,
        resource: None,
        gateway: None,
        sync: None,
        sync_conflict: None,
        moving: None,
        this_computer_only: false,
        cost: crate::wire::connectors::cost::Metadata::Unknown,
    }
}

/// A small vault: two AI sign-ins, an API key, a gateway, a search key and a
/// signed-out mail account.
fn sample() -> Vec<Connector> {
    let mut claude = row("claude", "Claude", "ai_models", Kind::Account, State::Ok);
    claude.identity = Some("person@example.com".into());
    claude.fusiform_provider_id = Some("anthropic".into());
    let mut voyage = row("voyage", "Voyage AI", "ai_models", Kind::ApiKey, State::Ok);
    voyage.fusiform_provider_id = Some("voyage".into());
    let mut gateway = row(
        "gw",
        "apikey:openai-gw-acme",
        "ai_models",
        Kind::ApiKey,
        State::Ok,
    );
    gateway.gateway = Some(Gateway {
        name: "Acme models".into(),
        vendor: "openai".into(),
        base_url: "https://models.acme.example".into(),
        auth: GatewayAuth {
            header: "Authorization".into(),
            scheme: Scheme::Bearer,
        },
        header_names: vec![],
    });
    let mut brave = row("brave", "Brave Search", "search", Kind::ApiKey, State::Ok);
    brave.provider = Some("brave".into());
    let mut gmail = row(
        "gmail",
        "Gmail",
        "communication",
        Kind::Account,
        State::SignedOut,
    );
    gmail.identity = Some("mail@example.org".into());
    vec![claude, voyage, gateway, brave, gmail]
}

fn found(rows: &[Connector], typed: &str) -> Vec<(&'static str, Vec<String>)> {
    groups(rows, typed, &Names::default(), |id| {
        (id == "anthropic").then_some("Anthropic")
    })
    .into_iter()
    .map(|group| {
        (
            group.heading,
            group.rows.iter().map(|row| row.id.clone()).collect(),
        )
    })
    .collect()
}

fn ids(rows: &[Connector], typed: &str) -> Vec<String> {
    found(rows, typed)
        .into_iter()
        .flat_map(|(_, ids)| ids)
        .collect()
}

#[test]
fn an_empty_query_keeps_every_group_and_row() {
    let rows = sample();
    assert_eq!(found(&rows, "  "), found(&rows, ""));
    assert_eq!(
        found(&rows, ""),
        [
            (
                "AI models",
                vec!["claude".into(), "voyage".into(), "gw".into()]
            ),
            ("Search", vec!["brave".into()]),
            ("Communication", vec!["gmail".into()]),
        ]
    );
}

#[test]
fn each_word_a_row_shows_finds_it_ignoring_case_and_spaces() {
    let rows = sample();
    // The row's name, anywhere inside it.
    assert_eq!(ids(&rows, " voyAGE "), ["voyage"]);
    assert_eq!(ids(&rows, "brave sea"), ["brave"]);
    // A gateway's own name, and the chip naming it a gateway.
    assert_eq!(ids(&rows, "acme"), ["gw"]);
    assert_eq!(ids(&rows, "gateway"), ["gw"]);
    // The provider: Model Catalog's name for it, and its id.
    assert_eq!(ids(&rows, "anthropic"), ["claude"]);
    assert_eq!(ids(&rows, "ANTHROP"), ["claude"]);
    // The account a sign-in is for.
    assert_eq!(ids(&rows, "person@"), ["claude"]);
    assert_eq!(ids(&rows, "example.org"), ["gmail"]);
    // The words for what kind of row it is, and how it stands.
    assert_eq!(ids(&rows, "api key"), ["voyage", "gw", "brave"]);
    assert_eq!(ids(&rows, "signed out"), ["gmail"]);
}

#[test]
fn v2_search_finds_key_labels_but_not_siblings_with_the_same_name() {
    let rows = crate::wire::connectors::decode_list(fixture_bytes!("connectors-v2/inventory.json"))
        .unwrap();
    // The studio key is listed under Voice & media too, as its groups say:
    // the search finds both of its listings and no sibling of its name.
    assert_eq!(
        found(&rows, "  STUDIO "),
        [
            (
                "AI models",
                vec![
                    "apikey:openai:studio".to_owned(),
                    "oauth:anthropic:studio".to_owned()
                ]
            ),
            ("Voice & media", vec!["apikey:openai:studio".to_owned()]),
        ]
    );
}

#[test]
fn v2_search_finds_the_served_plan_name_but_not_an_unlisted_tier() {
    let rows = crate::wire::connectors::decode_list(fixture_bytes!("connectors-v2/inventory.json"))
        .unwrap();
    assert_eq!(ids(&rows, " PRO "), ["oauth:anthropic:personal"]);
    assert!(ids(&rows, "unlisted").is_empty());
}

#[test]
fn a_group_heading_finds_its_rows_and_groups_with_no_match_hide() {
    let rows = sample();
    assert_eq!(found(&rows, "ai models").len(), 1);
    assert_eq!(
        found(&rows, "ai models")[0],
        (
            "AI models",
            vec!["claude".into(), "voyage".into(), "gw".into()]
        )
    );
    assert_eq!(
        found(&rows, "communication"),
        [("Communication", vec!["gmail".into()])]
    );
    // Only the Search group's heading and its key hold "search".
    assert_eq!(found(&rows, "search"), [("Search", vec!["brave".into()])]);
}

#[test]
fn a_query_nothing_holds_leaves_no_group_and_says_so() {
    let rows = sample();
    assert!(found(&rows, "zzz").is_empty());
    assert_eq!(nothing_matches("  zzz "), "Nothing matches “zzz”.");
}

#[test]
fn a_bot_is_found_by_its_heading_its_name_and_whose_it_is() {
    let face = BotFace {
        title: "acme-review-bot".into(),
        sub: "GitHub bot for Studio".into(),
        count: "3 repositories".into(),
        working: true,
    };
    assert!(finds_bot("", &face));
    assert!(finds_bot("BOTS", &face));
    assert!(finds_bot("review", &face));
    assert!(finds_bot("studio", &face));
    assert!(!finds_bot("voyage", &face));
}

#[test]
fn a_service_without_a_sign_in_is_found_by_its_line_and_its_groups_heading() {
    let finds = |typed| finds_service(typed, "Public holidays", Some("Berlin"));
    for typed in ["", " HOLI ", "berlin", "without a sign-in"] {
        assert!(finds(typed), "{typed:?}");
    }
    assert!(!finds("weather"));
    assert!(!finds_service("berlin", "Public holidays", None));
}

#[test]
fn the_secrets_tab_and_this_one_match_alike() {
    let query = Query::new("  ApI ");
    assert!(query.finds("OpenAI API key"));
    assert!(!query.finds("Gmail"));
    assert!(Query::new("").finds("anything"));
}
