use serde_json::{Value, json};

use super::plans::{PriceRead, plan_name, plan_picker};
use super::rows::{RowAction, copy_facts, row_buttons, row_status};
use super::{
    GITHUB, GOOGLE_WORKSPACE, LOGOS, Tile, add_tile, groups, logo, provider_name, provider_tile,
    row_tile, sign_in_page, words,
};
use crate::vault_view::Names;
use crate::wire::catalog::decode_provider_name;
use crate::wire::connectors::{
    Condition, ConditionReason, Connector, Kind, Plan, RefusalCode, Remedy, SetupState, SetupStep,
    State, Status, decode_list,
};
use crate::wire::login::{AccountId, Failure, Mode, Note, Provider, ProviderMode, Session};
use crate::wire::plans::decode_prices;

fn row(kind: Kind, state: State) -> Connector {
    Connector {
        id: "chatgpt:openai".into(),
        incarnation: "1".into(),
        kind,
        name: "ChatGPT".into(),
        category: None,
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

#[test]
fn groups_have_fixed_headings_and_keep_wire_order_inside_each_group() {
    let rows = [
        ("Uncategorised", None),
        ("Gmail", Some("communication")),
        ("ChatGPT", Some("ai_models")),
        ("Future category", Some("future")),
        ("Cloudflare", Some("infrastructure")),
        ("Claude", Some("ai_models")),
        ("Brave", Some("search")),
    ]
    .map(|(name, category)| Connector {
        name: name.into(),
        category: category.map(str::to_owned),
        ..row(Kind::Account, State::Ok)
    });
    let grouped = groups(&rows);
    assert_eq!(
        grouped
            .iter()
            .map(|group| group.heading)
            .collect::<Vec<_>>(),
        [
            "AI models",
            "Search",
            "Cloud services",
            "Communication",
            "Other",
        ]
    );
    assert_eq!(
        grouped
            .iter()
            .map(|group| group
                .rows
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        [
            vec!["ChatGPT", "Claude"],
            vec!["Brave"],
            vec!["Cloudflare"],
            vec!["Gmail"],
            vec!["Uncategorised", "Future category"],
        ]
    );
    assert_eq!(groups(&rows[2..3])[0].heading, "AI models");
    assert_eq!(groups(&rows[2..3]).len(), 1);
    assert!(groups(&[]).is_empty());
}

#[test]
fn status_words_are_fixed_for_every_state() {
    for (state, line, note) in [
        (State::Ok, None, None),
        (
            State::NeedsSignIn,
            Some("Needs a new sign-in"),
            Some("This sign-in stopped working. Nothing can use it until you sign in again."),
        ),
        (
            State::KeyRefused,
            Some("The provider refused this key"),
            Some("The provider refused this key. Nothing can use it until you replace it."),
        ),
        (
            State::SignedOut,
            Some("Signed out"),
            Some("Signed out here. Nothing can use it until you turn it back on."),
        ),
        (
            State::Damaged,
            Some("The vault can’t read this"),
            Some("The vault can’t read this. Remove it, then sign in or add the key again."),
        ),
        (
            State::Unknown,
            Some("Not working"),
            Some("The vault reports a state this app doesn’t know."),
        ),
    ] {
        let status = row_status(&row(Kind::Account, state), None);
        assert_eq!(
            (status.line.as_deref(), status.opened_note.as_deref()),
            (line, note)
        );
    }
}

fn button_labels(row: &Connector, opened: bool) -> Vec<String> {
    row_buttons(row, opened, None)
        .into_iter()
        .map(|button| button.label.into_owned())
        .collect()
}

#[test]
fn rest_and_opened_actions_follow_kind_and_status_without_duplicate_labels() {
    use State::*;

    let cases: [(Kind, State, &[&str], &[&str]); 12] = [
        (
            Kind::Account,
            Ok,
            &[],
            &["Set a plan…", "Sign in again", "Sign out", "Remove…"],
        ),
        (
            Kind::Account,
            NeedsSignIn,
            &["Sign in again"],
            &["Sign in again", "Set a plan…", "Sign out", "Remove…"],
        ),
        (
            Kind::Account,
            KeyRefused,
            &["Replace the key"],
            &[
                "Replace the key",
                "Set a plan…",
                "Sign in again",
                "Sign out",
                "Remove…",
            ],
        ),
        (
            Kind::Account,
            SignedOut,
            &["Turn back on"],
            &["Turn back on", "Set a plan…", "Sign in again", "Remove…"],
        ),
        (Kind::Account, Damaged, &[], &["Remove…"]),
        (
            Kind::Account,
            Unknown,
            &[],
            &["Set a plan…", "Sign in again", "Sign out", "Remove…"],
        ),
        (
            Kind::ApiKey,
            Ok,
            &[],
            &["Set a plan…", "Replace the key", "Remove…"],
        ),
        (
            Kind::ApiKey,
            NeedsSignIn,
            &["Sign in again"],
            &["Sign in again", "Set a plan…", "Replace the key", "Remove…"],
        ),
        (
            Kind::ApiKey,
            KeyRefused,
            &["Replace the key"],
            &["Replace the key", "Set a plan…", "Remove…"],
        ),
        (
            Kind::ApiKey,
            SignedOut,
            &["Turn back on"],
            &["Turn back on", "Set a plan…", "Replace the key", "Remove…"],
        ),
        (Kind::ApiKey, Damaged, &[], &["Remove…"]),
        (
            Kind::ApiKey,
            Unknown,
            &[],
            &["Set a plan…", "Replace the key", "Remove…"],
        ),
    ];
    for (kind, state, rest, opened) in cases {
        let mut row = row(kind, state);
        row.fusiform_provider_id = Some("openai".into());
        row.setup.push(SetupStep {
            step: "sign_in".into(),
            state: SetupState::Needed,
            remedy: Some(Remedy::SignInAgain),
        });
        assert_eq!(
            button_labels(&row, false),
            rest,
            "{kind:?}, {state:?} at rest"
        );
        assert_eq!(
            button_labels(&row, true),
            opened,
            "{kind:?}, {state:?} opened"
        );
        if state == SignedOut {
            assert_eq!(
                row_buttons(&row, false, None)[0].action,
                RowAction::TurnBackOn
            );
        }

        row.fusiform_provider_id = None;
        let without_plan_button = opened
            .iter()
            .copied()
            .filter(|label| *label != "Set a plan…")
            .collect::<Vec<_>>();
        assert_eq!(button_labels(&row, true), without_plan_button);
        row.condition = Some(condition(
            ConditionReason::ProviderVerificationRequired,
            Some("https://accounts.google.com/"),
        ));
        row.home_computer = Some("fed-computer:private".into());
        assert!(row_buttons(&row, false, None).is_empty());
        assert!(row_buttons(&row, true, None).is_empty());
        row.home_computer = None;
        row.kind = Kind::Unknown;
        assert!(row_buttons(&row, false, None).is_empty());
        assert!(row_buttons(&row, true, None).is_empty());
    }
}

fn condition(reason: ConditionReason, url: Option<&str>) -> Condition {
    Condition {
        reason,
        since_ms: 10,
        action_url: url.map(str::to_owned),
    }
}

#[test]
fn conditions_replace_status_only_when_ok_and_their_buttons_come_first() {
    use ConditionReason::*;
    let mut row = row(Kind::Account, State::Ok);
    row.name = "Antigravity".into();
    row.fusiform_provider_id = Some("google".into());
    let cases: [(ConditionReason, &str, &str, &[&str]); 3] = [
        (
            ProviderVerificationRequired,
            "Google wants you to confirm this account",
            "Nothing uses this sign-in until you confirm the account on Google’s page.",
            &["Open Google’s page", "I’ve confirmed it"],
        ),
        (
            ProviderIneligible,
            "Google says this account can’t use Antigravity",
            "Nothing uses this sign-in. Google gives no page to fix this from here.",
            &["Try it again"],
        ),
        (
            Unknown,
            "There’s a problem with this sign-in",
            "Nothing uses this sign-in until the problem is fixed.",
            &["Open the page", "Try it again"],
        ),
    ];
    for (reason, line, note, rest) in cases {
        row.condition = Some(condition(reason, Some("https://accounts.google.com/")));
        let status = row_status(&row, Some("Google"));
        assert_eq!(
            (status.line.as_deref(), status.opened_note.as_deref()),
            (Some(line), Some(note))
        );
        let shown = row_buttons(&row, false, Some("Google"));
        assert_eq!(
            shown
                .iter()
                .map(|button| button.label.as_ref())
                .collect::<Vec<_>>(),
            rest
        );
        assert_eq!(shown.last().unwrap().action, RowAction::ClearCondition);
        let opened = row_buttons(&row, true, Some("Google"));
        assert_eq!(
            opened
                .iter()
                .map(|button| button.label.as_ref())
                .collect::<Vec<_>>(),
            [
                rest,
                &["Set a plan…", "Sign in again", "Sign out", "Remove…"],
            ]
            .concat()
        );
    }

    row.condition = Some(condition(
        ProviderVerificationRequired,
        Some("https://accounts.google.com/"),
    ));
    for state in [
        State::NeedsSignIn,
        State::KeyRefused,
        State::SignedOut,
        State::Damaged,
        State::Unknown,
    ] {
        row.status.state = state;
        let mut without = row.clone();
        without.condition = None;
        assert_eq!(
            row_status(&row, Some("Google")),
            row_status(&without, Some("Google"))
        );
        for opened in [false, true] {
            assert_eq!(
                row_buttons(&row, opened, Some("Google")),
                row_buttons(&without, opened, Some("Google"))
            );
        }
    }
}

const SUSPENDED: &str = "Google suspended Antigravity access for this account.";
const APPEAL: &str = "Appeal to Google. Once Google restores access, choose ‘Google restored access’ so CortexKit can try this account again.";
const RESTORED: &str = "Google restored access";

/// The vault's pinned row with a verification condition, turned into one
/// Google suspended, in the vault's state `state`. The pinned examples hold
/// suspensions only as report receipts, not as a listed row, and the vault
/// refuses a suspension that carries a page, so the page goes.
fn recorded_suspension(state: &str) -> Connector {
    let pins: Value = serde_json::from_str(fixture!("login-conditions-v1/surfaces.json")).unwrap();
    let mut reply = pins["connectors_condition"].clone();
    let row = &mut reply["result"]["rows"][0];
    row["condition"] = json!({"reason":"provider_suspended","since_ms":7});
    row["status"]["state"] = json!(state);
    decode_list(&serde_json::to_vec(&reply).unwrap())
        .unwrap()
        .remove(0)
}

#[test]
fn google_suspension_outranks_ok_needs_sign_in_and_signed_out_and_offers_only_its_clear() {
    let cases: [(&str, &[&str]); 3] = [
        ("ok", &[RESTORED, "Sign out", "Remove…"]),
        ("needs_sign_in", &[RESTORED, "Sign out", "Remove…"]),
        ("signed_out", &[RESTORED, "Remove…"]),
    ];
    for (state, opened) in cases {
        let mut row = recorded_suspension(state);
        let status = row_status(&row, None);
        assert_eq!(
            (status.line.as_deref(), status.opened_note.as_deref()),
            (Some(SUSPENDED), Some(APPEAL)),
            "{state}"
        );
        assert_eq!(button_labels(&row, false), [RESTORED], "{state} at rest");
        assert_eq!(button_labels(&row, true), opened, "{state} opened");
        assert_eq!(
            row_buttons(&row, false, None)[0].action,
            RowAction::ClearCondition
        );

        // A row with a provider keeps its plan control, and a page the vault
        // should not have sent with a suspension is still not offered.
        row.fusiform_provider_id = Some("google".into());
        row.condition.as_mut().unwrap().action_url = Some("https://accounts.google.com/".into());
        assert_eq!(
            button_labels(&row, true),
            [&opened[..1], &["Set a plan…"], &opened[1..]].concat(),
            "{state} with a plan"
        );
        assert_eq!(row_status(&row, Some("Google")), status);
    }
}

#[test]
fn a_suspension_gives_damaged_unknown_refused_and_copied_rows_no_new_control() {
    for state in ["key_refused", "damaged", "future_state"] {
        let row = recorded_suspension(state);
        let mut without = row.clone();
        without.condition = None;
        assert_eq!(
            row_status(&row, None),
            row_status(&without, None),
            "{state}"
        );
        for opened in [false, true] {
            assert_eq!(
                row_buttons(&row, opened, None),
                row_buttons(&without, opened, None),
                "{state}, opened: {opened}"
            );
        }
    }
    for state in ["ok", "needs_sign_in", "signed_out"] {
        let mut row = recorded_suspension(state);
        row.home_computer = Some("fed-computer:known".into());
        for opened in [false, true] {
            assert!(row_buttons(&row, opened, None).is_empty(), "copy, {state}");
        }
        row.home_computer = None;
        row.kind = Kind::Unknown;
        for opened in [false, true] {
            assert!(
                row_buttons(&row, opened, None).is_empty(),
                "unknown kind, {state}"
            );
        }
    }
}

#[test]
fn a_suspended_copy_names_the_computer_that_keeps_it_and_offers_nothing_here() {
    const OLD_NOTE: &str = "Manage this sign-in on";
    for state in ["ok", "needs_sign_in", "signed_out"] {
        let mut copy = recorded_suspension(state);
        copy.setup.push(SetupStep {
            step: "home".into(),
            state: SetupState::Done,
            remedy: None,
        });
        for (home, place) in [
            ("fed-computer:known", "Studio Mac"),
            (
                "fed-computer:private",
                "the computer that keeps this account",
            ),
        ] {
            copy.home_computer = Some(home.into());
            let facts = copy_facts(&copy, &ComputerNames).unwrap();
            assert_eq!(
                facts.opened_note,
                format!(
                    "Appeal to Google. Once Google restores access, choose ‘Google restored access’ on {place}."
                ),
                "{state} on {home}"
            );
            assert_eq!(facts.home_step, None);
            let status = row_status(&copy, None);
            assert_eq!(
                (status.line.as_deref(), status.opened_note.as_deref()),
                (Some(SUSPENDED), None),
                "{state} on {home}: the note asking for a control drawn here"
            );
            assert!(!facts.opened_note.starts_with(OLD_NOTE));
            for opened in [false, true] {
                assert!(row_buttons(&copy, opened, None).is_empty());
            }
        }
        assert_eq!(
            copy_facts(&copy, &ComputerNames).unwrap().line,
            "Kept on another computer"
        );

        // A copy with no suspension keeps its own note and its state's, and
        // a suspended sign-in kept here keeps the suspension's own note.
        let mut ordinary = copy.clone();
        ordinary.condition = None;
        assert!(
            copy_facts(&ordinary, &ComputerNames)
                .unwrap()
                .opened_note
                .starts_with(OLD_NOTE)
        );
        copy.home_computer = None;
        assert_eq!(row_status(&copy, None).opened_note.as_deref(), Some(APPEAL));
    }
    let mut ordinary = row(Kind::Account, State::NeedsSignIn);
    ordinary.home_computer = Some("fed-computer:known".into());
    assert_eq!(
        row_status(&ordinary, None).opened_note.as_deref(),
        Some("This sign-in stopped working. Nothing can use it until you sign in again.")
    );
}

#[test]
fn a_suspension_outside_antigravity_reads_as_an_unknown_condition_and_never_names_google() {
    let mut claude = recorded_suspension("ok");
    claude.name = "Claude".into();
    claude.groups = vec!["anthropic-native".into(), "llm-provider".into()];
    let mut unknown = claude.clone();
    unknown.condition.as_mut().unwrap().reason = ConditionReason::Unknown;
    for state in [State::Ok, State::NeedsSignIn, State::SignedOut] {
        claude.status.state = state;
        unknown.status.state = state;
        let status = row_status(&claude, None);
        assert_eq!(status, row_status(&unknown, None), "{state:?}");
        for opened in [false, true] {
            let labels = button_labels(&claude, opened);
            assert_eq!(labels, button_labels(&unknown, opened), "{state:?}");
            assert!(!labels.iter().any(|label| label.contains("Google")));
        }
        assert!(!format!("{status:?}").contains("Google"), "{state:?}");
    }
    claude.status.state = State::Ok;
    assert_eq!(
        row_status(&claude, None).line.as_deref(),
        Some("There’s a problem with this sign-in")
    );
    assert_eq!(button_labels(&claude, false), ["Try it again"]);
}

#[test]
fn a_mixed_list_shows_the_suspension_on_its_own_row_and_leaves_the_others_as_they_were() {
    let verification: Value =
        serde_json::from_str(fixture!("login-conditions-v1/surfaces.json")).unwrap();
    let verification =
        decode_list(&serde_json::to_vec(&verification["connectors_condition"]).unwrap())
            .unwrap()
            .remove(0);
    let rows = [
        recorded_suspension("needs_sign_in"),
        row(Kind::Account, State::NeedsSignIn),
        verification,
        row(Kind::Account, State::SignedOut),
        recorded_suspension("signed_out"),
    ];
    let shown: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row_status(row, None).line.unwrap().into_owned(),
                button_labels(row, false),
            )
        })
        .collect();
    // The recorded row's name is only its id, whose kind is never shown.
    let fixture_name = "antigravity:condition-fixture";
    assert_eq!(
        shown,
        [
            (SUSPENDED.to_owned(), vec![RESTORED.to_owned()]),
            (
                "Needs a new sign-in".to_owned(),
                vec!["Sign in again".to_owned()]
            ),
            (
                format!("{fixture_name} wants you to confirm this account"),
                vec![
                    format!("Open {fixture_name}’s page"),
                    "I’ve confirmed it".to_owned()
                ]
            ),
            ("Signed out".to_owned(), vec!["Turn back on".to_owned()]),
            (SUSPENDED.to_owned(), vec![RESTORED.to_owned()]),
        ]
    );
}

#[test]
fn condition_page_requires_https_exact_host_and_no_userinfo() {
    let mut row = row(Kind::Account, State::Ok);
    for (reason, clear) in [
        (
            ConditionReason::ProviderVerificationRequired,
            "I’ve confirmed it",
        ),
        (ConditionReason::Unknown, "Try it again"),
    ] {
        for bad in [
            None,
            Some("http://accounts.google.com/"),
            Some("https://accounts.google.com.evil.test/"),
            Some("https://evil.test/accounts.google.com"),
            Some("https://accounts.google.com@evil.test/"),
            Some("https://evil.test@accounts.google.com/"),
            Some("https://evil.test:pass@accounts.google.com/"),
            Some("https://@accounts.google.com/"),
            Some("https://accounts.google.com./"),
            Some("https://accounts.google.com%2eevil.test/"),
            Some("https://evil.test\\@accounts.google.com/"),
            Some("https://accounts.google.com:not-a-port/"),
            Some("https:///accounts.google.com/"),
            Some("https://accounts.google.com\t/"),
            Some("//accounts.google.com/"),
        ] {
            row.condition = Some(condition(reason, bad));
            assert_eq!(button_labels(&row, false), [clear], "URL: {bad:?}");
        }
        row.condition = Some(condition(
            reason,
            Some("https://ACCOUNTS.GOOGLE.COM:443/verify?email=a@b"),
        ));
        let buttons = row_buttons(&row, false, None);
        let RowAction::OpenPage(page) = &buttons[0].action else {
            panic!("a verified Google page should be offered")
        };
        assert_eq!(
            page.as_str(),
            "https://accounts.google.com/verify?email=a@b"
        );
        assert!(!format!("{page:?}").contains("a@b"));
    }
}

struct ComputerNames;

impl Names for ComputerNames {
    fn agent(&self, _: &str) -> Option<String> {
        None
    }
    fn computer(&self, id: &str) -> Option<String> {
        (id == "fed-computer:known").then(|| "Studio Mac".into())
    }
    fn this_computer(&self) -> Option<String> {
        None
    }
}

#[test]
fn copy_uses_a_computer_name_and_the_home_step_without_exposing_an_id() {
    let mut row = row(Kind::Account, State::NeedsSignIn);
    assert!(copy_facts(&row, &ComputerNames).is_none());
    row.home_computer = Some("fed-computer:known".into());
    row.identity = Some("person@example.com".into());
    row.setup.push(SetupStep {
        step: "sign_in".into(),
        state: SetupState::Needed,
        remedy: Some(Remedy::SignInAgain),
    });
    row.setup.push(SetupStep {
        step: "home".into(),
        state: SetupState::Done,
        remedy: None,
    });
    let named = copy_facts(&row, &ComputerNames).unwrap();
    assert_eq!(named.line, "Kept on Studio Mac");
    assert_eq!(named.home_step, None);
    assert_eq!(named.opened_note, "Manage this sign-in on Studio Mac.");
    assert_eq!(
        row_status(&row, None).line.as_deref(),
        Some("Needs a new sign-in")
    );

    row.home_computer = Some("fed-computer:private".into());
    row.setup[1].state = SetupState::Needed;
    let unnamed = copy_facts(&row, &ComputerNames).unwrap();
    assert_eq!(unnamed.line, "Kept on another computer");
    assert_eq!(unnamed.home_step, Some("The last check didn\u{2019}t work"));
    assert_eq!(
        unnamed.opened_note,
        "Manage this sign-in on the computer that keeps it."
    );
    row.setup[1].state = SetupState::Unknown;
    assert_eq!(
        copy_facts(&row, &ComputerNames).unwrap().home_step,
        Some("Not checked with that computer yet")
    );
    row.setup.pop();
    assert_eq!(
        copy_facts(&row, &ComputerNames).unwrap().home_step,
        Some("Not checked with that computer yet")
    );
}

/// A service shows its logo wherever the app has one, whether Model Catalog
/// or only the vault names its provider. The row's own id names none.
#[test]
fn a_provider_shows_its_logo_wherever_the_app_has_one() {
    let mut row = row(Kind::Account, State::Ok);
    assert_eq!(row_tile(&row, &row.name), Tile::Initial(Some('C')));
    let entry = |id: &str| Provider {
        id: "chatgpt:openai".into(),
        provider: id.into(),
        display_name: "A provider".into(),
        client: Default::default(),
        resource_required: false,
        mode: ProviderMode::Browser,
        account_id: AccountId::None,
        device_option: false,
        fields: vec![],
        media_choice: false,
        warning: None,
        key_url: None,
        note: None,
    };
    for id in [
        "openai",
        "anthropic",
        "google",
        "cloudflare-workers-ai",
        "deepseek",
        "elevenlabs",
        "github-copilot",
        "openrouter",
    ] {
        row.fusiform_provider_id = Some(id.into());
        row.provider = None;
        assert_eq!(row_tile(&row, &row.name), Tile::Logo(id));
        assert_eq!(add_tile(&entry(id)), Tile::Logo(id));
        row.fusiform_provider_id = None;
        row.provider = Some(id.into());
        assert_eq!(
            row_tile(&row, &row.name),
            Tile::Logo(id),
            "the vault's name"
        );
    }
    // The services the app has no logo for keep their letter.
    for id in ["brave", "exa", "antigravity", "future"] {
        row.fusiform_provider_id = Some(id.into());
        assert_eq!(logo(id), None);
        assert_eq!(row_tile(&row, &row.name), Tile::Initial(Some('C')));
        assert_eq!(add_tile(&entry(id)), Tile::Initial(Some('A')));
    }
    assert!(LOGOS.is_sorted(), "found by a binary search");
    // Whoever moves or shortens the list takes logos from the tiles.
    assert_eq!(LOGOS.len(), 215);
    for id in LOGOS {
        assert_eq!(provider_tile(Some(id), "A name"), Tile::Logo(id));
    }
}

/// The vault gives a provider beside a model provider's row alone. For any
/// other service the row's id says what it is for.
#[test]
fn a_key_shows_the_logo_of_the_service_its_id_names() {
    let mut row = row(Kind::Account, State::Ok);
    let letter = Tile::Initial(Some('C'));
    for (id, tile) in [
        ("apikey:github", Tile::Logo(GITHUB)),
        ("apikey:github:bakery-orders", Tile::Logo(GITHUB)),
        ("oauth:google-workspace:ada", Tile::Logo(GOOGLE_WORKSPACE)),
        // A server at an address, and an id of a form this app doesn't know.
        ("oauth:mcp:github", letter),
        ("opaque:github", letter),
    ] {
        row.id = id.into();
        assert_eq!(row_tile(&row, &row.name), tile, "{id}");
    }
}

#[test]
fn provider_words_use_the_last_good_catalog_name_or_the_row_name() {
    let catalog_name = decode_provider_name(br#"{"result":{"models":{"one":{"provider.name":"Google"},"two":{"provider.name":"Google"}}}}"#).unwrap();
    let mut row = row(Kind::Account, State::Ok);
    row.name = "Antigravity".into();
    row.condition = Some(condition(
        ConditionReason::ProviderVerificationRequired,
        None,
    ));
    assert_eq!(provider_name(&row, catalog_name.as_deref()), "Antigravity");
    row.fusiform_provider_id = Some("google".into());
    assert_eq!(provider_name(&row, catalog_name.as_deref()), "Google");
    assert_eq!(
        row_status(&row, catalog_name.as_deref()).line.as_deref(),
        Some("Google wants you to confirm this account")
    );
    for missing in [None, Some("")] {
        assert_eq!(
            row_status(&row, missing).line.as_deref(),
            Some("Antigravity wants you to confirm this account")
        );
    }
}

#[test]
fn plan_picker_offers_named_or_priced_tiers_and_uses_names_with_tier_fallback() {
    let priced = decode_prices(
        br#"{"result":{"prices":[
        {"provider_id":"openai","tier":"plus","name":"Plus","price":{"minor_units":2000}},
        {"provider_id":"openai","tier":"team","name":"Team"},
        {"provider_id":"openai","tier":"retired","price":null},
        {"provider_id":"anthropic","tier":"free","name":"Other plan","price":{"minor_units":0}},
        {"provider_id":"openai","tier":"free","price":{"minor_units":0}}
    ]}}"#,
    )
    .unwrap();
    let prices = PriceRead {
        last_good: Some(&priced),
        failure: None,
        ..PriceRead::default()
    };
    let mut row = row(Kind::Account, State::Ok);
    row.plan = Some(Plan {
        tier: "plus".into(),
        name: None,
        source: "detected".into(),
    });
    assert!(plan_picker(&row, prices).is_none());

    row.fusiform_provider_id = Some("openai".into());
    let picker = plan_picker(&row, prices).unwrap();
    assert_eq!(
        picker
            .plans
            .iter()
            .map(|plan| (plan.tier.as_str(), plan_name(plan).into_owned()))
            .collect::<Vec<_>>(),
        [
            ("plus", "Plus".to_owned()),
            ("team", "Team".to_owned()),
            ("free", "free".to_owned()),
        ]
    );
    assert_eq!(picker.empty, None);
    assert_eq!(picker.clear, None);

    let plan = row.plan.as_mut().unwrap();
    plan.tier = "retired".into();
    plan.source = "operator".into();
    assert_eq!(
        plan_picker(&row, prices).unwrap().clear,
        Some("Let the vault find it")
    );
    row.plan = None;
    assert_eq!(plan_picker(&row, prices).unwrap().clear, None);
}

#[test]
fn unnamed_priced_plans_are_named_by_provider_and_price() {
    let fixtures: Value =
        serde_json::from_slice(fixture_bytes!("fusiform-plan-prices/served-payloads.json"))
            .unwrap();
    let response = &fixtures["plan.prices — Pro 200 Sol Ultrafast"]["response"];
    let served = decode_prices(&serde_json::to_vec(response).unwrap()).unwrap();
    assert_eq!(
        served
            .iter()
            .map(|plan| (plan.tier.as_str(), plan_name(plan).into_owned()))
            .collect::<Vec<_>>(),
        [
            ("plus", "Plus".to_owned()),
            ("pro_100", "OpenAI, $100 a month".to_owned()),
            ("pro_200", "OpenAI, $200 a month".to_owned()),
            ("pro_500", "OpenAI, $500 a month".to_owned()),
        ]
    );

    let priced = decode_prices(
        br#"{"prices":[
        {"provider_id":"x","tier":"cents","provider_name":"X",
         "price":{"currency":"USD","exponent":2,"minor_units":123450,"period":"month"}},
        {"provider_id":"x","tier":"nanos","provider_name":"X",
         "price":{"currency":"USD","exponent":9,"minor_units":20000000000,"period":"year"}},
        {"provider_id":"x","tier":"part_cent","provider_name":"X",
         "price":{"currency":"USD","exponent":3,"minor_units":125,"period":"month"}},
        {"provider_id":"x","tier":"euro","provider_name":"X",
         "price":{"currency":"EUR","exponent":2,"minor_units":10000,"period":"month"}},
        {"provider_id":"x","tier":"euro_cents","provider_name":"X",
         "price":{"currency":"EUR","exponent":2,"minor_units":9905,"period":"month"}},
        {"provider_id":"x","tier":"no_provider","provider_name":" ",
         "price":{"currency":"USD","exponent":2,"minor_units":2000,"period":"month"}}
    ]}"#,
    )
    .unwrap();
    assert_eq!(
        priced
            .iter()
            .map(|plan| (plan.tier.as_str(), plan_name(plan).into_owned()))
            .collect::<Vec<_>>(),
        [
            ("cents", "X, $1,234.50 a month".to_owned()),
            ("nanos", "X, $20 a year".to_owned()),
            ("part_cent", "X, USD 0.125 a month".to_owned()),
            ("euro", "X, EUR 100 a month".to_owned()),
            ("euro_cents", "X, EUR 99.05 a month".to_owned()),
            ("no_provider", "$20 a month".to_owned()),
        ]
    );
}

#[test]
fn plan_with_an_unreadable_price_stays_listed_under_its_tier() {
    let priced = decode_prices(
        br#"{"prices":[
        {"provider_id":"openai","tier":"pro_100","provider_name":"OpenAI",
         "price":{"amount":"100 dollars"}},
        {"provider_id":"openai","tier":"pro_200","provider_name":"OpenAI",
         "price":{"currency":"USD","exponent":2,"minor_units":20000,"period":" "}},
        {"provider_id":"openai","tier":"pro_500","provider_name":"OpenAI",
         "price":{"currency":"USD","exponent":40,"minor_units":50000,"period":"month"}}
    ]}"#,
    )
    .unwrap();
    let mut row = row(Kind::Account, State::Ok);
    row.fusiform_provider_id = Some("openai".into());
    let picker = plan_picker(
        &row,
        PriceRead {
            last_good: Some(&priced),
            failure: None,
            ..PriceRead::default()
        },
    )
    .unwrap();
    assert_eq!(
        picker
            .plans
            .iter()
            .map(|plan| plan_name(plan).into_owned())
            .collect::<Vec<_>>(),
        ["pro_100", "pro_200", "pro_500"]
    );
}

#[test]
fn plan_picker_distinguishes_pending_failed_and_answered_empty() {
    let mut row = row(Kind::ApiKey, State::Ok);
    row.fusiform_provider_id = Some("openai".into());
    let pending = plan_picker(&row, PriceRead::default()).unwrap();
    assert!(pending.plans.is_empty());
    assert_eq!((pending.empty, pending.failure), (None, None));

    let failure = "Model Catalog didn’t answer in time.";
    let failed = plan_picker(
        &row,
        PriceRead {
            last_good: None,
            failure: Some(failure),
            ..PriceRead::default()
        },
    )
    .unwrap();
    assert!(failed.plans.is_empty());
    assert_eq!((failed.empty, failed.failure), (None, Some(failure)));

    let answered = plan_picker(
        &row,
        PriceRead {
            last_good: Some(&[]),
            failure: None,
            ..PriceRead::default()
        },
    )
    .unwrap();
    assert!(answered.plans.is_empty());
    assert_eq!(
        (answered.empty, answered.failure),
        (Some("No plans are listed for this provider"), None)
    );

    let last_good = decode_prices(
        br#"{"prices":[{"provider_id":"openai","tier":"plus","name":"Plus","price":{}}]}"#,
    )
    .unwrap();
    for read_failure in [None, Some(failure)] {
        let prices = PriceRead {
            last_good: Some(&last_good),
            failure: read_failure,
            ..PriceRead::default()
        };
        let picker = plan_picker(&row, prices).unwrap();
        assert_eq!((picker.empty, picker.failure), (None, read_failure));
        assert_eq!(picker.plans.len(), 1);
        assert_eq!(plan_name(picker.plans[0]), "Plus");
    }
}

#[test]
fn sign_in_links_use_only_the_pages_for_the_current_mode() {
    let mut session = Session {
        session: "session".into(),
        mode: Mode::Device,
        url: Some("https://example.com/enter".into()),
        url_complete: Some("https://example.com/enter?code=secret-marker".into()),
        user_code: None,
    };
    assert_eq!(
        sign_in_page(&session).unwrap().as_str(),
        "https://example.com/enter?code=secret-marker"
    );
    session.url_complete = Some("http://example.com/enter?code=secret-marker".into());
    assert!(sign_in_page(&session).is_none());
    session.url_complete = None;
    assert_eq!(
        sign_in_page(&session).unwrap().as_str(),
        "https://example.com/enter"
    );
    session.url_complete = Some("https://example.com/not-this-mode".into());
    for mode in [Mode::Loopback, Mode::Paste] {
        session.mode = mode;
        assert_eq!(
            sign_in_page(&session).unwrap().as_str(),
            "https://example.com/enter"
        );
    }
    for mode in [Mode::Unknown, Mode::Key] {
        session.mode = mode;
        assert!(sign_in_page(&session).is_none());
    }
    session.mode = Mode::Loopback;
    session.url = Some("https://@example.com/".into());
    assert!(sign_in_page(&session).is_none());
}

#[test]
fn unknown_sign_in_words_have_safe_fallbacks() {
    assert_eq!(words::add_mode(ProviderMode::Key), Some("API key"));
    assert_eq!(words::add_mode(ProviderMode::Device), Some("Code"));
    assert_eq!(words::add_mode(ProviderMode::Browser), Some("Browser"));
    assert_eq!(words::add_mode(ProviderMode::Unknown), None);
    assert_eq!(
        words::no_providers_match(" acme ").as_deref(),
        Some("No providers match “acme”.")
    );
    assert_eq!(words::no_providers_match(" "), None);
    let long = "x".repeat(80);
    assert_eq!(
        words::no_providers_match(&long),
        Some(format!("No providers match “{}…”.", "x".repeat(66)))
    );
    assert_eq!(
        words::add_step_title(true, "DeepSeek"),
        "Add a key for DeepSeek"
    );
    assert_eq!(
        words::add_step_title(false, "ChatGPT"),
        "Sign in to ChatGPT"
    );
    let panel = words::panel(Mode::Unknown, "Antigravity", "Google");
    assert_eq!(panel.title, "The sign-in wasn’t finished");
    assert_eq!(
        panel.text,
        "The sign-in didn’t finish. Nothing was changed."
    );
    assert_eq!(
        words::failure(Failure::Unknown, Mode::Key, "Google"),
        "The sign-in didn’t finish. Nothing was changed."
    );
    assert_eq!(
        words::failure(Failure::Expired, Mode::Device, "Google"),
        "It wasn’t finished in time, so the vault stopped waiting. Nothing was changed."
    );
    assert_eq!(
        words::failure(Failure::Expired, Mode::Paste, "Google"),
        "It wasn’t finished within 5 minutes, so the vault stopped waiting. Nothing was changed."
    );
    assert_eq!(
        words::done_notes(&[Note::Unknown], "Antigravity"),
        ["Saved."]
    );
    assert_eq!(
        words::done_notes(
            &[Note::KeyUnchecked, Note::Unknown, Note::KeyUnvalidated],
            "Antigravity"
        ),
        [
            "Saved without checking the key.",
            "Saved. Antigravity has no way to check a key, so it was saved unchecked.",
        ]
    );
    assert_eq!(
        words::refusal(RefusalCode::Unknown, "Google", None),
        "The vault refused this."
    );
    assert_eq!(
        words::refusal(RefusalCode::NotFound, "Google", None),
        "This is no longer in the vault."
    );
    // Trying again is offered only where it can help.
    for (code, class, words) in [
        (
            "discovery_failed",
            "transient",
            "Airtable can\u{2019}t be reached right now. Try again later.",
        ),
        (
            "discovery_failed",
            "permanent",
            "Airtable doesn\u{2019}t describe its sign-in in a way CortexKit can use.",
        ),
        (
            "registration_refused",
            "permanent",
            "Airtable only lets in programs it has approved, and CortexKit isn\u{2019}t one of them yet.",
        ),
        (
            "mcp_client_document_changed",
            "permanent",
            "CortexKit\u{2019}s own sign-in details don\u{2019}t match. Update CortexKit.",
        ),
    ] {
        let reply = serde_json::json!({
            "error": {"code": code, "class": class, "message": "For the log."}
        });
        let refused = crate::wire::connectors::decode_list(&serde_json::to_vec(&reply).unwrap());
        let Err(crate::wire::connectors::ReplyError::Refused { code: read, .. }) = refused else {
            panic!("{code} is a refusal");
        };
        assert_eq!(words::refusal(read, "Airtable", None), words, "{code}");
    }
}

/// The vault's `conflict` is its refusal of a change to a row that changed
/// since the page read it. The sentence names what changed as the page
/// names it, or says "This" where the caller has no name.
#[test]
fn a_stale_change_names_what_changed_or_says_this() {
    let body = br#"{"result":{"error":{"code":"conflict","message":"row changed"}}}"#;
    let Err(crate::wire::connectors::ReplyError::Refused { code, .. }) =
        crate::wire::connectors::decode_ack(body)
    else {
        panic!("expected a refusal")
    };
    assert_eq!(code, RefusalCode::Conflict);
    assert_eq!(
        words::refusal(code, "OpenAI", Some("ChatGPT")),
        "ChatGPT changed somewhere else before your change arrived, so nothing was changed. This page now shows the latest. Try again."
    );
    for name in [None, Some(""), Some("  ")] {
        assert_eq!(
            words::refusal(code, "OpenAI", name),
            "This changed somewhere else before your change arrived, so nothing was changed. This page now shows the latest. Try again.",
            "{name:?}"
        );
    }
}

/// The vault's and the daemon's refusal codes that Sign-ins & keys can
/// meet, a stale row's and a stale reviewed set's among them, and one no
/// version knows yet.
const CODES: &[&str] = &[
    "bus_key_reserved",
    "not_found",
    "invalid_params",
    "login_provider_unknown",
    "login_provider_unsupported",
    "provider_required",
    "operator_op_not_allowed",
    "op_version_unsupported",
    "login_session_limit",
    "login_port_busy",
    "scope_not_allowed",
    "scope_not_granted",
    "account_changed",
    "client_mismatch",
    "refresh_token_missing",
    "login_session_unknown",
    "login_session_closed",
    "callback_invalid",
    "provider_error",
    "login_start_failed",
    "store_error",
    "exists",
    "connect_ref_bound",
    "conflict",
    "fenced",
    "fleet_key_reserved",
    "gateway_fixed",
    "github_app_companion_protected",
    "corrupt",
    "needs_reauth",
    "invalid_plan_tier",
    "invalid_category_name",
    "invalid_principal",
    "invalid_provider_id",
    "declared_grant",
    "member_grant_sharing_switch",
    "condition_home_owned",
    "remote_record_home_watch",
    "credential_id_is_remote",
    "phone_access_off",
    "policy_root_protected",
    "transfer_key_protected",
    "transfer_key_reserved",
    "sync_conflict_unresolved",
    "statement_outdated",
    "row_changed",
    "reviewed_set",
    "set_changed",
    "cancelled",
    "expired",
    "provider_denied",
    "key_rejected",
    "kind_mismatch",
    "approval_declined",
    "approval_unavailable",
    "approval_invalid",
    "secret_basic_auth_disabled",
    "secret_local_programs_disabled",
    "name_exists",
    "already_exists",
    "secret_setup_incomplete",
    "pending_limit",
    "limit_exceeded",
    "secret_home_elsewhere",
    "remote_setup_incomplete",
    "secret_multi_host_disabled",
    "secret_port_unsupported",
    "secret_key_unusable",
    "unknown_method",
    "invalid_credential_id",
    "recovery_key_changed",
    "recovery_key_exists",
    "no_recovery_key",
    "recovery_change_unfinished",
    "recovery_key_unreadable",
    "no_recovery_change",
    "operator_carrier_required",
    "password_rejected",
    "request_unknown",
    "file_limit_reached",
    "recovery_busy",
    "recovery_key_mismatch",
    "recovery_input_invalid",
    "recovery_file_invalid",
    "invalid_gateway_settings",
    "empty_key",
    "invalid_name",
    "gateway_name",
    "catalog_provider",
    "invalid_fields",
    "invalid_field",
    "wrong_provider_mode",
    "unknown_provider",
    "a_future_code",
];

/// Fails when `sentence` shows a code: the person can't act on one, so a
/// code goes to the log alone. Every code above but a few plain English
/// words (`conflict`, `exists`, `expired`) has an underscore, and no
/// sentence the person reads needs one.
fn assert_no_code(sentence: &str, case: &str) {
    assert!(!sentence.contains('_'), "{case} shows a code: {sentence}");
}

/// Every refusal sentence on Sign-ins & keys, for every code it can be
/// given: the sign-ins' and keys' refusals and endings, the forms that add
/// a key, the secrets, and the recovery key's steps.
#[test]
fn no_refusal_sentence_on_sign_ins_shows_a_code() {
    use crate::sign_ins::gateway::{KeyForm, fields_refusal_words, refusal_words};
    use crate::sign_ins::{passkey_file, recovery, recovery_choice, secrets};
    use crate::wire::{login::create, recovery as recovery_wire, secrets as secrets_wire};

    for &code in CODES {
        let refused: RefusalCode = serde_json::from_value(json!(code)).unwrap();
        for name in [None, Some("ChatGPT")] {
            assert_no_code(&words::refusal(refused, "OpenAI", name), code);
        }
        let ended: Failure = serde_json::from_value(json!(code)).unwrap();
        for mode in [
            Mode::Key,
            Mode::Device,
            Mode::Loopback,
            Mode::Paste,
            Mode::Unknown,
        ] {
            assert_no_code(&words::failure(ended, mode, "OpenAI"), code);
        }

        let body = json!({"result": {"error": {"code": code, "field": code, "rule": code}}});
        let Err(create::Failure::Refused(refusal)) =
            create::decode_created(&serde_json::to_vec(&body).unwrap())
        else {
            panic!("{code} is a refusal of a new key")
        };
        for form in [KeyForm::Gateway, KeyForm::Plain, KeyForm::Fields] {
            assert_no_code(&refusal_words(&refusal, form), code);
        }
        assert_no_code(&fields_refusal_words(&refusal, |_| None), code);

        let secret = secrets_wire::Failure::Refused {
            code: code.into(),
            remedy_member: None,
            key_unusable: None,
        };
        assert_no_code(secrets::refusal(&secret), code);
        for kind in [
            secrets::Kind::AgentApiKey,
            secrets::Kind::SiteLogin,
            secrets::Kind::LocalProgram,
            secrets::Kind::Unknown,
        ] {
            assert_no_code(&secrets::put_refusal(kind, &secret), code);
        }
        for committed in [false, true] {
            if let Some((sentence, _)) = secrets::delete_refused("Atlas", &secret, committed) {
                assert_no_code(&sentence, code);
            }
        }

        for transient in [false, true] {
            let failures = [
                recovery_wire::Failure::Refused {
                    code: code.into(),
                    transient,
                    reason: Some(code.into()),
                    retry_after_ms: None,
                },
                recovery_wire::Failure::Route(code.into()),
            ];
            for failure in &failures {
                assert_no_code(recovery::words::refusal(failure), code);
                assert_no_code(recovery_choice::words::refusal(failure), code);
                for expired in [false, true] {
                    assert_no_code(passkey_file::words::refusal(failure, expired), code);
                }
            }
        }
    }
}
