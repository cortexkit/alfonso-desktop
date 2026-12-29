use super::*;
use crate::sign_ins::groups;
use crate::wire::connectors::{Gateway, GatewayAuth, Scheme, State, Status, decode_list};

fn row(id: &str, kind: Kind, category: Option<&str>, groups: &[&str]) -> Connector {
    Connector {
        id: id.into(),
        incarnation: "1".into(),
        kind,
        name: id.into(),
        category: category.map(str::to_owned),
        label: None,
        added_at_ms: None,
        status: Status { state: State::Ok },
        setup: vec![],
        permissions: vec![],
        scopes: None,
        identity: None,
        account_id: None,
        plan: None,
        condition: None,
        groups: groups.iter().map(|group| (*group).to_owned()).collect(),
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

fn key(id: &str, category: Option<&str>, groups: &[&str]) -> Connector {
    row(id, Kind::ApiKey, category, groups)
}

fn names<'a>(grouped: &[crate::sign_ins::Group<'a>]) -> Vec<(&'static str, Vec<&'a str>)> {
    grouped
        .iter()
        .map(|group| {
            (
                group.heading,
                group.rows.iter().map(|row| row.id.as_str()).collect(),
            )
        })
        .collect()
}

#[test]
fn each_use_the_vault_groups_lists_the_key_once_under_its_section_in_order() {
    use Section::*;
    // Synthetic: DeepSeek's key serves
    // models and web search; ElevenLabs is for voice and media alone, though
    // the vault reports the AI models category for it; one key carries tags
    // that name no use beside one that does; one has no groups at all.
    let rows = [
        key("brave", Some("search"), &["web-search"]),
        key(
            "deepseek",
            Some("ai_models"),
            &["web-search", "llm-provider"],
        ),
        key("elevenlabs", Some("ai_models"), &["media-provider"]),
        key(
            "openai",
            Some("ai_models"),
            &["future-tag", "llm-provider", "llm-provider"],
        ),
        key("voyage", Some("embeddings"), &["embedding-provider"]),
        key("gateway", Some("ai_models"), &["llm-gateway"]),
        key("cloudflare", None, &["infrastructure"]),
        key("slack", None, &["connector"]),
        key("missing", Some("search"), &[]),
        key(
            "unknown",
            Some("ai_models"),
            &["antigravity-native", "future"],
        ),
        key("nothing", None, &[]),
    ];
    assert_eq!(sections(&rows[1]), [AiModels, Search]);
    assert_eq!(sections(&rows[2]), [VoiceMedia], "no category added");
    assert_eq!(sections(&rows[3]), [AiModels], "once, unknown tag ignored");
    assert_eq!(sections(&rows[8]), [Search], "the category, with no groups");
    assert_eq!(sections(&rows[9]), [AiModels], "no group names a use");
    assert_eq!(sections(&rows[10]), [Other]);
    assert_eq!(
        names(&groups(&rows)),
        [
            (
                "AI models",
                vec!["deepseek", "openai", "gateway", "unknown"]
            ),
            ("Embeddings", vec!["voyage"]),
            ("Search", vec!["brave", "deepseek", "missing"]),
            ("Voice & media", vec!["elevenlabs"]),
            ("Cloud services", vec!["cloudflare"]),
            ("Communication", vec!["slack"]),
            ("Other", vec!["nothing"]),
        ]
    );
    let grouped = groups(&rows);
    assert!(
        grouped
            .iter()
            .all(|group| group.heading == group.section.heading())
    );
    // Both listings are the very same vault row, not a copy of it.
    assert!(std::ptr::eq(grouped[0].rows[0], grouped[2].rows[1]));
}

#[test]
fn one_recorded_deepseek_key_is_listed_twice_and_fal_only_under_media() {
    let rows = decode_list(include_bytes!(
        "../../../../../fixtures/connectors-v2/inventory-groups.json"
    ))
    .unwrap();
    assert_eq!(rows.len(), 2);
    let listed = groups(&rows);
    assert_eq!(
        names(&listed),
        [
            ("AI models", vec!["apikey:deepseek"]),
            ("Search", vec!["apikey:deepseek"]),
            ("Voice & media", vec!["apikey:fal"]),
        ]
    );
    assert!(std::ptr::eq(listed[0].rows[0], listed[1].rows[0]));
}

#[test]
fn the_recorded_inventory_lists_the_openai_keys_under_models_and_media() {
    let rows = decode_list(include_bytes!(
        "../../../../../fixtures/connectors-v2/inventory.json"
    ))
    .unwrap();
    assert_eq!(
        names(&groups(&rows)),
        [
            (
                "AI models",
                vec![
                    "apikey:openai:personal",
                    "apikey:openai:studio",
                    "oauth:anthropic:personal",
                    "oauth:anthropic:studio",
                ]
            ),
            ("Embeddings", vec!["apikey:voyage"]),
            (
                "Voice & media",
                vec!["apikey:openai:personal", "apikey:openai:studio"]
            ),
            ("Other", vec!["apikey:muse"]),
        ]
    );
}

#[test]
fn listings_of_one_key_differ_by_section_and_their_slugs_never_overlap() {
    let one = Listing::new(Section::AiModels, "deepseek");
    let two = Listing::new(Section::Search, "deepseek");
    assert_ne!(one, two);
    assert_eq!(one, Listing::new(Section::AiModels, "deepseek".to_owned()));
    for (at, section) in Section::ALL.iter().enumerate() {
        assert_eq!(section.index(), at);
        for other in Section::ALL {
            if other != *section {
                assert!(
                    !other.slug().starts_with(section.slug()),
                    "{other:?} {section:?}"
                );
            }
        }
    }
}

#[test]
fn the_plan_stays_on_one_listing_of_a_shared_key() {
    use Section::*;
    let mut deepseek = key(
        "deepseek",
        Some("ai_models"),
        &["web-search", "llm-provider"],
    );
    deepseek.fusiform_provider_id = Some("deepseek".into());
    assert_eq!(plan_section(&deepseek), AiModels);
    assert!(shows_plan(&deepseek, AiModels) && !shows_plan(&deepseek, Search));
    let set_plan = |section| {
        buttons(&deepseek, section, true, None)
            .iter()
            .any(|button| button.action == RowAction::SetPlan)
    };
    assert!(set_plan(AiModels));
    assert!(!set_plan(Search));
    // Every other button is offered on both listings.
    let without_plan = |section| {
        buttons(&deepseek, section, true, None)
            .into_iter()
            .filter(|button| button.action != RowAction::SetPlan)
            .collect::<Vec<_>>()
    };
    assert_eq!(without_plan(AiModels), without_plan(Search));

    // A key for one use keeps its plan there, even under Embeddings or
    // Search.
    let mut voyage = key("voyage", Some("embeddings"), &["embedding-provider"]);
    voyage.fusiform_provider_id = Some("voyage".into());
    assert_eq!(plan_section(&voyage), Embeddings);
    assert!(
        buttons(&voyage, Embeddings, true, None)
            .iter()
            .any(|button| button.action == RowAction::SetPlan)
    );
    assert_eq!(
        plan_section(&key("brave", Some("search"), &["web-search"])),
        Search
    );
    // Several uses without models: the first other than Search.
    assert_eq!(
        plan_section(&key(
            "x",
            None,
            &["web-search", "media-provider", "connector"]
        )),
        VoiceMedia
    );
    assert_eq!(
        plan_section(&key("x", None, &["web-search", "embedding-provider"])),
        Embeddings
    );
}

#[test]
fn an_opened_shared_listing_names_the_other_sections_in_words_for_its_kind() {
    use Section::*;
    let deepseek = key(
        "deepseek",
        Some("ai_models"),
        &["llm-provider", "web-search"],
    );
    let shared = super::shared(&deepseek, AiModels).unwrap();
    assert_eq!(
        shared.sentence(),
        "This is the same key shown under Search. Replacing or removing it affects both uses."
    );
    assert_eq!(shared.others().collect::<Vec<_>>(), [Search]);
    assert_eq!(
        super::shared(&deepseek, Search).unwrap().sentence(),
        "This is the same key shown under AI models. Replacing or removing it affects both uses."
    );
    let three = key("x", None, &["llm-provider", "web-search", "media-provider"]);
    let shared = super::shared(&three, Search).unwrap();
    assert_eq!(
        shared.sentence(),
        "This is the same key shown under AI models and Voice & media. Replacing or removing it affects all three uses."
    );
    assert_eq!(
        shared.parts,
        [
            Part::Words("This is the same key shown under ".into()),
            Part::Section(AiModels),
            Part::Words(" and ".into()),
            Part::Section(VoiceMedia),
            Part::Words(". Replacing or removing it affects all three uses.".into()),
        ]
    );
    let four = key(
        "x",
        None,
        &["llm-provider", "web-search", "media-provider", "connector"],
    );
    assert_eq!(
        super::shared(&four, Communication).unwrap().sentence(),
        "This is the same key shown under AI models, Search and Voice & media. Replacing or removing it affects all four uses."
    );
    let account = row(
        "claude",
        Kind::Account,
        None,
        &["llm-provider", "connector"],
    );
    assert_eq!(
        super::shared(&account, AiModels).unwrap().sentence(),
        "This is the same sign-in shown under Communication. Signing out or removing it affects both uses."
    );
    let mut gateway = key("gw", None, &["llm-gateway", "web-search"]);
    gateway.gateway = Some(Gateway {
        name: "acme".into(),
        vendor: "openai".into(),
        base_url: "https://gateway.example.com/v1".into(),
        auth: GatewayAuth {
            header: "authorization".into(),
            scheme: Scheme::Bearer,
        },
        header_names: vec![],
    });
    assert_eq!(
        super::shared(&gateway, Search).unwrap().sentence(),
        "This is the same gateway shown under AI models. Removing it affects both uses."
    );
    assert_eq!(replace_scope(&gateway), None, "a gateway can't be replaced");
    // One use: no sentence and no scope lines.
    let single = key("brave", Some("search"), &["web-search"]);
    assert_eq!(super::shared(&single, Search), None);
    assert_eq!(remove_scope(&single), None);
    assert_eq!(replace_scope(&single), None);
    assert_eq!(
        remove_scope(&three).as_deref(),
        Some("This removes it from AI models, Search and Voice & media.")
    );
    assert_eq!(
        replace_scope(&deepseek).as_deref(),
        Some("The new key replaces it under AI models and Search.")
    );
    assert_eq!(
        remove_scope(&account).as_deref(),
        Some("This removes it from AI models and Communication.")
    );
    assert_eq!(replace_scope(&account), None);
}

#[test]
fn a_new_keys_form_says_what_goes_on_with_the_old_key() {
    let mut one = key("brave", Some("search"), &["web-search"]);
    one.status.state = State::Ok;
    assert_eq!(
        replace_running(&one),
        Some("Work that is running now can still use the old key until it ends.")
    );
    // Nothing runs on a key that the provider refuses.
    one.status.state = State::KeyRefused;
    assert_eq!(replace_running(&one), None);
    // Signing in again isn't a new key.
    one.status.state = State::Ok;
    one.kind = Kind::Account;
    assert_eq!(replace_running(&one), None);
}
