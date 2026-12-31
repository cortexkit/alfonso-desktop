use serde_json::{Value, json};

use super::*;
use crate::wire::fleet::IdentityUpdate;

const CONNECTED: Link = Link::Connected {
    modules: 25,
    ready: 25,
};

fn fonsos(ids: &[&str]) -> Fleet {
    let mut fleet = Fleet::default();
    let agents = ids
        .iter()
        .map(|id| {
            serde_json::from_value(json!({
                "agentId": id, "displayName": id, "tag": "", "labels": [], "role": "head",
            }))
            .unwrap()
        })
        .collect();
    fleet.apply(IdentityUpdate::Listed(agents));
    fleet
}

fn placed(status: &str, stale: bool) -> Place {
    serde_json::from_value(json!({
        "agent_id": "ada", "status": status, "holder_name": null, "archive_id": null,
        "archived_on": null, "archived_on_name": null, "stale": stale, "moving": null,
    }))
    .unwrap()
}

/// The page over a live fleet whose computers all answer.
fn shown(fleet: &Fleet, place: Option<&Place>) -> Option<Page> {
    page(
        Source::Live,
        &CONNECTED,
        fleet,
        Others::Answer,
        |_| place,
        None,
    )
}

#[test]
fn a_list_of_fonsos_that_was_read_and_is_empty_shows_the_page() {
    assert_eq!(shown(&fonsos(&[]), None), Some(Page::Welcome));
}

/// The rule that matters most: a person with Fonsos is never welcomed as a
/// new one because a read is late or failed.
#[test]
fn a_failed_or_missing_list_never_shows_the_page() {
    let unread = Fleet::default();
    assert_eq!(shown(&unread, None), None, "not read yet");

    let mut failed = Fleet::default();
    failed.apply(IdentityUpdate::Failed("It timed out.".into()));
    assert_eq!(shown(&failed, None), None, "the first read failed");

    let mut later = fonsos(&[]);
    later.apply(IdentityUpdate::Failed("It timed out.".into()));
    assert_eq!(shown(&later, None), None, "the newest read failed");
    later.apply(IdentityUpdate::Unchanged);
    assert_eq!(
        shown(&later, None),
        Some(Page::Welcome),
        "the read recovered"
    );

    for link in [
        Link::Connecting,
        Link::Unavailable("CortexKit isn’t running.".into()),
    ] {
        let page = page(
            Source::Live,
            &link,
            &fonsos(&[]),
            Others::Answer,
            |_| None,
            None,
        );
        assert_eq!(page, None, "{link:?}");
    }
}

#[test]
fn a_silent_or_unread_computer_keeps_the_page_away() {
    for others in [Others::Silent, Others::Unread] {
        let page = page(
            Source::Live,
            &CONNECTED,
            &fonsos(&[]),
            others,
            |_| None,
            None,
        );
        assert_eq!(page, None, "{others:?}");
    }
}

#[test]
fn archived_fonsos_alone_show_the_page_as_no_active_fonso() {
    let fleet = fonsos(&["ada", "lin"]);
    let archived = placed("archived", false);
    assert_eq!(shown(&fleet, Some(&archived)), Some(Page::Archived));
    assert_eq!(Page::Archived.title(), "No active Fonso");

    // Any doubt about where one lives counts it as active.
    assert_eq!(shown(&fleet, None), None, "its place isn't read");
    assert_eq!(shown(&fleet, Some(&placed("archived", true))), None);
    let here = placed("held_here", false);
    let one_left = page(
        Source::Live,
        &CONNECTED,
        &fleet,
        Others::Answer,
        |id| Some(if id == "ada" { &here } else { &archived }),
        None,
    );
    assert_eq!(one_left, None, "one is still active");
}

#[test]
fn the_page_goes_as_soon_as_a_fonso_is_hired_or_listed() {
    let empty = fonsos(&[]);
    let hired = page(
        Source::Live,
        &CONNECTED,
        &empty,
        Others::Answer,
        |_| None,
        Some("agent_00000002"),
    );
    assert_eq!(hired, None, "hired, and not listed yet");
    assert_eq!(shown(&fonsos(&["ada"]), None), None);
}

#[test]
fn the_design_sample_never_shows_the_page() {
    let page = page(
        Source::Sample,
        &CONNECTED,
        &fonsos(&[]),
        Others::Answer,
        |_| None,
        None,
    );
    assert_eq!(page, None);
}

fn providers() -> Vec<Provider> {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .unwrap();
    let body = serde_json::to_vec(&sample["login.providers"]["ask"]["reply"]["body"]).unwrap();
    crate::wire::login::decode_providers(&body).unwrap()
}

fn row(id: &str, name: &str, kind: &str, state: &str, group: &str) -> Connector {
    serde_json::from_value(json!({
        "id": id, "incarnation": "one", "kind": kind, "name": name, "category": "ai_models",
        "status": {"state": state}, "setup": [], "permissions": [],
        "identity": (kind == "account").then_some("ada@example.com"), "plan": null,
        "condition": null, "groups": [group], "home_computer": null,
        "fusiform_provider_id": null, "provider": null,
    }))
    .unwrap()
}

#[test]
fn step_one_offers_the_three_first_sign_ins_the_vault_has() {
    let rows = plans(&providers(), &[]);
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["ChatGPT", "Claude", "Google"]);
    assert!(rows.iter().all(|row| row.state == PlanState::Open));

    // A vault that doesn't offer one has no row for it.
    let mut fewer = providers();
    fewer.retain(|entry| entry.id != "oauth:google");
    let rows = plans(&fewer, &[]);
    assert_eq!(rows.len(), 2);
}

#[test]
fn a_connected_sign_in_says_whose_it_is_and_other_connected_providers_follow() {
    let rows = [
        row("chatgpt:openai", "ChatGPT", "account", "ok", "llm-provider"),
        row(
            "oauth:anthropic",
            "Claude",
            "account",
            "needs_sign_in",
            "llm-provider",
        ),
        row(
            "apikey:deepseek",
            "DeepSeek",
            "api_key",
            "ok",
            "llm-provider",
        ),
        row(
            "apikey:brave",
            "Brave Search",
            "api_key",
            "ok",
            "web-search",
        ),
    ];
    let shown: Vec<_> = plans(&providers(), &rows)
        .into_iter()
        .map(|plan| (plan.name, plan.state))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "ChatGPT".into(),
                PlanState::Done("Signed in as ada@example.com".into())
            ),
            (
                "Claude".into(),
                PlanState::Broken {
                    words: "Needs a new sign-in".into(),
                    row: "oauth:anthropic".into()
                }
            ),
            ("Google".into(), PlanState::Open),
            ("DeepSeek".into(), PlanState::Done("Key added".into())),
        ],
        "a key for web search alone is no AI plan"
    );
    assert_eq!(has_plan(Some(&rows)), Some(true));
    assert_eq!(
        has_plan(Some(&rows[1..2])),
        Some(false),
        "a broken sign-in is none"
    );
    assert_eq!(has_plan(Some(&rows[3..])), Some(false));
    assert_eq!(has_plan(None), None, "an unread list says nothing");
}

const NONE: Models = Models::Listed { any: false };
const SOME: Models = Models::Listed { any: true };

fn state(models: [Models; 3], plan: Option<bool>) -> Ready {
    ready(&models, plan, Registry::Read)
}

fn not(words: &str) -> Ready {
    Ready::Not(words.into())
}

#[test]
fn step_two_waits_for_a_plan_then_for_the_models_then_opens() {
    let reading = || [Models::Reading, Models::Reading, Models::Reading];
    assert_eq!(state(reading(), Some(false)), not(PLAN_FIRST));
    assert_eq!(state([NONE, NONE, NONE], Some(false)), not(PLAN_FIRST));
    assert_eq!(
        state(reading(), None),
        not(CHECKING),
        "the vault isn't read"
    );
    assert_eq!(state(reading(), Some(true)), not(CHECKING));
    assert_eq!(
        state([NONE, Models::Reading, NONE], Some(true)),
        not(CHECKING)
    );
    assert_eq!(state([SOME, Models::Reading, NONE], None), Ready::On(0));
    // Claude's plan alone runs in Claude Code, New Fonso's second harness.
    assert_eq!(state([NONE, SOME, NONE], Some(true)), Ready::On(1));
}

#[test]
fn step_two_says_why_no_model_can_be_used() {
    let refused = Models::Failed("Routing isn't ready.".into());
    assert_eq!(state([NONE, NONE, NONE], Some(true)), not(NO_MODEL));
    assert_eq!(
        state([NONE, refused.clone(), NONE], Some(true)),
        not(NO_MODEL),
        "one harness that can't be asked isn't the reason"
    );
    assert_eq!(
        state([refused.clone(), refused.clone(), refused], Some(true)),
        not("Routing isn't ready.")
    );
}

#[test]
fn step_two_waits_for_the_workspaces_it_makes_a_place_in() {
    let models = [SOME, NONE, NONE];
    assert!(!ready(&models, Some(true), Registry::Reading).on());
    assert!(!ready(&models, Some(true), Registry::Unread).on());
}

fn listing(value: Value) -> Listing {
    serde_json::from_value(value).unwrap()
}

#[test]
fn the_two_choices_make_their_places_or_use_the_ones_there_are() {
    let none = listing(json!({"workspaces": [], "projects": []}));
    let new = |name: &str| Space::New { name: name.into() };
    assert_eq!(
        assistant_place(&none, &fonsos(&[])),
        (new("Personal"), new_personal("Personal".into()))
    );
    assert_eq!(partner_space(&none), new("Projects"));

    // What an earlier try made is used, not made twice.
    let made = listing(json!({
        "workspaces": [{"workspaceId": "wk-personal", "name": "Personal", "root": null}],
        "projects": [{"projectId": "pj-personal", "name": "Personal",
                      "workspaceId": "wk-personal", "roots": []}],
    }));
    let (space, spot) = assistant_place(&made, &fonsos(&[]));
    assert!(matches!(&space, Space::Listed { id, .. } if id == "wk-personal"));
    assert!(matches!(&spot, Spot::Project { id, .. } if id == "pj-personal"));
    // The one workspace there is takes a partner's folder.
    assert_eq!(partner_space(&made), space);

    let two = listing(json!({
        "workspaces": [{"workspaceId": "wk-a", "name": "Personal", "root": null},
                       {"workspaceId": "wk-b", "name": "Studio", "root": null}],
        "projects": [],
    }));
    assert_eq!(partner_space(&two), new("Projects"));
}

#[test]
fn an_assistants_name_is_the_first_free_one() {
    assert_eq!(assistant_name(&[]), "Assistant");
    assert_eq!(assistant_name(&["assistant"]), "Assistant-2");
}

#[test]
fn the_links_follow_the_account_the_scan_and_the_archive() {
    use Later::*;
    assert_eq!(later(Page::Welcome, false, false), [Phone, Backup]);
    assert!(asks_for_account(Page::Welcome, false));
    assert!(!asks_for_account(Page::Welcome, true));
    assert!(!asks_for_account(Page::Archived, false));
    assert_eq!(
        later(Page::Archived, false, false),
        [Archive, Phone, Backup, Account]
    );
    assert_eq!(later(Page::Welcome, true, true), [Phone, Backup, OldChats]);
    assert_eq!(
        later(Page::Archived, true, false),
        [Archive, Phone, Backup],
        "the archive stands first"
    );
    assert!(
        !Page::Archived.connects(Some(true)),
        "a plan is connected already"
    );
    assert!(!Page::Archived.connects(None));
    assert!(Page::Archived.connects(Some(false)));
    assert!(Page::Welcome.connects(Some(true)));
}
