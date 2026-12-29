//! The models Settings offers, read from recorded Routing replies.
//!
//! The runner-wide replies `broca-live-catalog`, `api-key-alias-only` (both
//! for broca) and `with-tiers` (for thalamus-harness) are used unchanged, as
//! production asks: the runner alone, with no harness. Replies built here
//! are named synthetic where they are made.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;

const BROCA: &str = RUNNERS[0];
const THALAMUS: &str = RUNNERS[1];
const TIMED_OUT: &str = "AI Model Routing didn\u{2019}t answer in time.";

/// A recorded Routing request and its reply or refusal.
fn pinned(set: &str, name: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/{set}/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn runner_wide(name: &str) -> Value {
    pinned("route-head-choices-v1", name)
}

/// The recorded reply's bytes, as Routing sent them.
fn reply_of(pair: &Value) -> Vec<u8> {
    serde_json::to_vec(&pair["reply"]).unwrap()
}

/// A synthetic Routing reply for `runner` listing `models`.
fn synthetic(runner: &str, models: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {
        "catalog_version": "7", "runner_module": runner, "models": models
    }}))
    .unwrap()
}

/// A synthetic row; `billing` is left out when None.
fn row(provider: &str, model: &str, billing: Option<&str>) -> Value {
    let mut row = json!({"provider": provider, "model": model, "service_tiers": ["standard"]});
    if let Some(billing) = billing {
        row["billing"] = billing.into();
    }
    row
}

fn refusal(message: &str) -> CallError {
    CallError::Module(
        serde_json::from_value(json!({"code": "internal", "message": message, "detail": null}))
            .unwrap(),
    )
}

fn timed_out() -> CallError {
    CallError::OutcomeUnknown(Box::new(std::io::Error::other("deadline passed")))
}

fn unreachable() -> CallError {
    CallError::NotSent(Box::new(std::io::Error::other("connection refused")))
}

/// Reads `runner` through a sender that answers its one request with `reply`.
async fn read(runner: &str, reply: Result<Vec<u8>, CallError>) -> Settled {
    let mut reply = Some(reply);
    read_runner_using(runner, |sent| {
        assert_eq!(sent, params(runner));
        std::future::ready(reply.take().expect("one request per runner"))
    })
    .await
}

/// An attempt whose two answers arrive in the order given.
fn attempt(answers: [(&str, Settled); 2]) -> Attempt {
    let mut attempt = Attempt::start();
    for (runner, settled) in answers {
        assert!(attempt.settle(attempt.id(), runner, settled));
    }
    attempt
}

/// Both arrival orders of the same two answers; they must agree.
fn both_orders(broca: Settled, thalamus: Settled) -> Attempt {
    let first = attempt([(BROCA, broca.clone()), (THALAMUS, thalamus.clone())]);
    let second = attempt([(THALAMUS, thalamus), (BROCA, broca)]);
    assert_eq!(
        first.outcome(),
        second.outcome(),
        "arrival order changed it"
    );
    first
}

fn pairs(offers: &[Offer]) -> Vec<(&str, &str)> {
    offers
        .iter()
        .map(|offer| (offer.provider.as_str(), offer.model.as_str()))
        .collect()
}

fn listed(attempt: &Attempt) -> &[Offer] {
    match attempt.outcome() {
        Outcome::Listed(offers) => offers,
        other => panic!("expected a full list, got {other:?}"),
    }
}

fn billing(attempt: &Attempt, provider: &str, model: &str) -> Billing {
    attempt
        .offer(provider, model)
        .unwrap_or_else(|| panic!("{provider}/{model} is not offered"))
        .billing
}

#[test]
fn each_runner_is_asked_with_no_harness() {
    // The recorded requests are the ones production sends.
    assert_eq!(
        runner_wide("broca-live-catalog")["request"]["params"],
        params(BROCA)
    );
    assert_eq!(
        runner_wide("with-tiers")["request"]["params"],
        params(THALAMUS)
    );
}

#[tokio::test]
async fn replies_from_different_catalogs_both_count_in_either_order() {
    let live = runner_wide("broca-live-catalog");
    let tiers = runner_wide("with-tiers");
    assert_ne!(
        live["reply"]["result"]["catalog_version"], tiers["reply"]["result"]["catalog_version"],
        "the two replies come from different catalogs"
    );
    let attempt = both_orders(
        read(BROCA, Ok(reply_of(&live))).await,
        read(THALAMUS, Ok(reply_of(&tiers))).await,
    );
    let offers = listed(&attempt);
    assert_eq!(offers.len(), 27);
    // By provider then model, as the model dialog orders routing's list.
    assert!(pairs(offers).windows(2).all(|w| w[0] < w[1]));
    // Routing marks some models pin-only: it never puts an agent on them by
    // itself, only when a person chooses them. Settings offers them all the
    // same, as these recorded pin-only models show.
    assert_eq!(
        billing(&attempt, "anthropic", "claude-haiku-5-5"),
        Billing::Subscription
    );
    assert_eq!(billing(&attempt, "openai", "pinned"), Billing::Subscription);
    // thalamus-harness's model that is not pin-only is offered beside them.
    assert_eq!(billing(&attempt, "openai", "a-head"), Billing::Subscription);
    // A paid model only one runner lists stays paid, beside a same-named
    // model of another provider.
    assert_eq!(
        billing(&attempt, "opencode", "gpt-6.1-sol"),
        Billing::PayPerToken
    );
    assert_eq!(
        billing(&attempt, "openai", "gpt-6.1-sol"),
        Billing::Subscription
    );
    assert_eq!(
        attempt.offer("opencode", "gpt-6.1-sol").unwrap().value(),
        "opencode/gpt-6.1-sol"
    );
}

#[tokio::test]
async fn an_api_key_model_and_the_same_model_on_a_subscription_stay_apart() {
    let attempt = both_orders(
        read(BROCA, Ok(reply_of(&runner_wide("api-key-alias-only")))).await,
        read(THALAMUS, Ok(reply_of(&runner_wide("with-tiers")))).await,
    );
    assert_eq!(
        pairs(listed(&attempt)),
        [
            ("openai", "a-head"),
            ("openai", "pinned"),
            ("openai-platform", "a-head")
        ]
    );
    assert_eq!(
        billing(&attempt, "openai-platform", "a-head"),
        Billing::PayPerToken
    );
    assert_eq!(billing(&attempt, "openai", "a-head"), Billing::Subscription);
}

#[tokio::test]
async fn billing_is_known_only_where_every_listing_of_the_pair_agrees() {
    // Synthetic replies that overlap.
    let broca = synthetic(
        BROCA,
        json!([
            row("openai", "shared", Some("subscription")),
            row("openai", "disputed", Some("subscription")),
            row("z", "unmarked", Some("subscription")),
            row("xai", "broca-only", Some("per_token")),
            row("q", "odd", Some("credits")),
        ]),
    );
    let thalamus = synthetic(
        THALAMUS,
        json!([
            row("openai", "shared", Some("subscription")),
            row("openai", "disputed", Some("per_token")),
            row("z", "unmarked", None),
            row("google", "thalamus-only", Some("free")),
        ]),
    );
    let attempt = both_orders(
        read(BROCA, Ok(broca)).await,
        read(THALAMUS, Ok(thalamus)).await,
    );
    assert_eq!(listed(&attempt).len(), 6, "each exact pair once");
    assert_eq!(billing(&attempt, "openai", "shared"), Billing::Subscription);
    assert_eq!(billing(&attempt, "openai", "disputed"), Billing::Unknown);
    assert_eq!(billing(&attempt, "z", "unmarked"), Billing::Unknown);
    // A runner that doesn't list a pair says nothing about its billing.
    assert_eq!(billing(&attempt, "xai", "broca-only"), Billing::PayPerToken);
    assert_eq!(billing(&attempt, "google", "thalamus-only"), Billing::Free);
    assert_eq!(billing(&attempt, "q", "odd"), Billing::Unknown);
}

#[tokio::test]
async fn harness_narrowed_bodies_keep_each_provider_and_billing_apart() {
    // Recorded replies to harness-narrowed requests, used here only as
    // reply bodies for the row and billing rules.
    let pi = pinned("route-head-choices-platform-v1", "pi");
    let opencode2 = pinned("route-head-choices-platform-v1", "opencode2");
    let a = read(THALAMUS, Ok(reply_of(&pi))).await;
    let b = read(THALAMUS, Ok(reply_of(&opencode2))).await;
    let Settled::Listed(pi) = a else {
        panic!("{a:?}")
    };
    let Settled::Listed(opencode2) = b else {
        panic!("{b:?}")
    };
    assert_eq!(pi.len(), 8);
    assert_eq!(opencode2.len(), 5);
    let find = |offers: &[Offer], provider: &str, model: &str| {
        offers
            .iter()
            .find(|o| o.provider == provider && o.model == model)
            .map(|o| o.billing)
    };
    assert_eq!(find(&pi, "openai", "shared"), Some(Billing::Subscription));
    assert_eq!(
        find(&pi, "openai-platform", "shared"),
        Some(Billing::PayPerToken)
    );
    assert_eq!(
        find(&opencode2, "openai", "shared-fixture"),
        Some(Billing::Subscription)
    );
    assert_eq!(
        find(&opencode2, "openai-platform", "shared-fixture"),
        Some(Billing::PayPerToken)
    );
}

#[tokio::test]
async fn a_reply_about_another_runner_fails_the_runner_asked_about() {
    let tiers = reply_of(&runner_wide("with-tiers"));
    assert_eq!(
        read(BROCA, Ok(tiers.clone())).await,
        Settled::Failed(Failure::OtherRunner)
    );
    let attempt = both_orders(
        read(BROCA, Ok(tiers.clone())).await,
        read(THALAMUS, Ok(tiers)).await,
    );
    assert_eq!(
        attempt.outcome(),
        Outcome::Partial(attempt.offers()),
        "only thalamus-harness's own list is offered"
    );
    assert_eq!(
        pairs(attempt.offers()),
        [("openai", "a-head"), ("openai", "pinned")]
    );
}

#[tokio::test]
async fn a_body_that_does_not_decode_fails_the_runner_but_a_bad_row_is_only_skipped() {
    // Synthetic: one row lacks the service tiers routing's contract
    // requires, so the whole reply is unreadable; no row of it is offered.
    let mut missing = row("openai", "no-tiers", Some("subscription"));
    missing.as_object_mut().unwrap().remove("service_tiers");
    let unreadable = synthetic(BROCA, json!([row("openai", "fine", None), missing]));
    assert_eq!(
        read(BROCA, Ok(unreadable)).await,
        Settled::Failed(Failure::Unreadable)
    );
    assert_eq!(
        read(BROCA, Ok(b"not json".to_vec())).await,
        Settled::Failed(Failure::Unreadable)
    );
    // Synthetic: every row decodes, but one names its model with a space.
    let mixed = synthetic(
        BROCA,
        json!([
            row("openai", "fine", None),
            row("openai", "two words", None)
        ]),
    );
    let Settled::Listed(offers) = read(BROCA, Ok(mixed)).await else {
        panic!("a reply with good rows is used");
    };
    assert_eq!(pairs(&offers), [("openai", "fine")]);
}

#[test]
fn a_row_names_a_model_only_with_a_clean_provider_and_model() {
    for (provider, model) in [
        ("openai", "gpt-6.1-sol"),
        ("OpenAI", "GPT-6.1-Sol"),
        ("openrouter", "anthropic/claude"),
        ("p", "p/m"),
    ] {
        assert!(usable(provider, model), "{provider} {model}");
    }
    for (provider, model) in [
        ("", "m"),
        ("p", ""),
        (" ", "m"),
        ("p", "\t"),
        ("p", "two words"),
        ("p ", "m"),
        ("p", "m\u{a0}"),
        ("p", "m\n"),
        ("p", "m\u{7}"),
        ("p\u{0}", "m"),
        ("a/b", "m"),
    ] {
        assert!(!usable(provider, model), "{provider:?} {model:?}");
    }
}

#[tokio::test]
async fn a_list_of_only_bad_rows_fails_but_an_empty_list_is_an_answer() {
    let bad = synthetic(BROCA, json!([row("a/b", "m", None), row("p", " ", None)]));
    assert_eq!(
        read(BROCA, Ok(bad)).await,
        Settled::Failed(Failure::NoUsableRows)
    );
    assert_eq!(
        read(BROCA, Ok(synthetic(BROCA, json!([])))).await,
        Settled::Listed(Vec::new())
    );
}

#[tokio::test]
async fn a_model_named_after_its_provider_is_a_pair_of_its_own() {
    // Synthetic: `p` lists both `m` and `p/m`, and spelling differs only in
    // case for another pair.
    let broca = synthetic(
        BROCA,
        json!([
            row("p", "m", Some("subscription")),
            row("p", "p/m", Some("subscription")),
            row("P", "M", Some("subscription")),
        ]),
    );
    let thalamus = synthetic(THALAMUS, json!([row("p", "p/m", Some("subscription"))]));
    let attempt = both_orders(
        read(BROCA, Ok(broca)).await,
        read(THALAMUS, Ok(thalamus)).await,
    );
    assert_eq!(
        pairs(listed(&attempt)),
        [("P", "M"), ("p", "m"), ("p", "p/m")]
    );
    let short = attempt.offer("p", "m").unwrap();
    let long = attempt.offer("p", "p/m").unwrap();
    assert_eq!(short.value(), "p/m");
    assert_eq!(long.value(), "p/p/m");
    assert_eq!(attempt.offer("P", "M").unwrap().value(), "P/M");
    // The catalog's id for both is the same, which is why it only names.
    assert_eq!(short.name_id(), long.name_id());
}

#[tokio::test]
async fn a_catalog_only_model_is_never_offered_even_when_routing_fails() {
    let catalog_only = ("302ai", "MiniMax-M1");
    let attempt = both_orders(
        read(BROCA, Ok(reply_of(&runner_wide("broca-live-catalog")))).await,
        read(THALAMUS, Ok(reply_of(&runner_wide("with-tiers")))).await,
    );
    assert!(attempt.offer(catalog_only.0, catalog_only.1).is_none());
    assert!(
        listed(&attempt)
            .iter()
            .all(|offer| offer.provider != "302ai")
    );
    let failed = both_orders(
        read(BROCA, Err(timed_out())).await,
        read(THALAMUS, Err(refusal("no"))).await,
    );
    assert!(failed.offers().is_empty());
    assert_eq!(failed.outcome(), Outcome::Failed(TIMED_OUT));
}

#[tokio::test]
async fn nothing_shows_until_every_request_has_settled() {
    let mut attempt = Attempt::start();
    assert_eq!(attempt.outcome(), Outcome::Loading);
    let broca = read(BROCA, Ok(reply_of(&runner_wide("broca-live-catalog")))).await;
    assert!(attempt.settle(attempt.id(), BROCA, broca));
    assert!(!attempt.settled());
    assert_eq!(attempt.outcome(), Outcome::Loading);
    assert!(attempt.offers().is_empty(), "no rows before both answer");
    assert!(attempt.offer("openai", "gpt-6.1-sol").is_none());
    assert!(attempt.settle(attempt.id(), THALAMUS, Settled::Failed(Failure::Refused)));
    assert!(attempt.settled());
    assert!(matches!(attempt.outcome(), Outcome::Partial(offers) if offers.len() == 25));
}

#[tokio::test]
async fn empty_answers_and_failures_end_as_their_own_outcomes() {
    let empty = |runner| synthetic(runner, json!([]));
    let none = both_orders(
        read(BROCA, Ok(empty(BROCA))).await,
        read(THALAMUS, Ok(empty(THALAMUS))).await,
    );
    assert_eq!(none.outcome(), Outcome::NoModels);
    // One empty answer beside one failure is a failure, never "no models".
    let one_failed = both_orders(
        read(BROCA, Ok(empty(BROCA))).await,
        read(THALAMUS, Err(refusal("internal error at routing.rs:12"))).await,
    );
    assert_eq!(one_failed.outcome(), Outcome::Failed(UNUSABLE));
    let other_failed = both_orders(
        read(BROCA, Err(unreachable())).await,
        read(THALAMUS, Ok(empty(THALAMUS))).await,
    );
    assert_eq!(
        other_failed.outcome(),
        Outcome::Failed("AI Model Routing can\u{2019}t be reached right now.")
    );
    // Rows from one runner beside a failure of the other show as partial.
    let partial = both_orders(
        read(BROCA, Err(timed_out())).await,
        read(THALAMUS, Ok(reply_of(&runner_wide("with-tiers")))).await,
    );
    assert!(matches!(partial.outcome(), Outcome::Partial(offers) if offers.len() == 2));
}

#[tokio::test]
async fn a_runner_out_of_reach_gives_the_reason_whatever_answered_first() {
    // broca timing out beside a thalamus-harness refusal reads as the
    // timeout, in either order.
    let attempt = both_orders(
        read(BROCA, Err(timed_out())).await,
        read(THALAMUS, Err(refusal("thalamus refused"))).await,
    );
    assert_eq!(attempt.outcome(), Outcome::Failed(TIMED_OUT));
    let attempt = both_orders(
        read(BROCA, Err(refusal("broca refused"))).await,
        read(THALAMUS, Err(timed_out())).await,
    );
    assert_eq!(attempt.outcome(), Outcome::Failed(TIMED_OUT));
    // With both out of reach, broca's words come first.
    let attempt = both_orders(
        read(BROCA, Err(unreachable())).await,
        read(THALAMUS, Err(timed_out())).await,
    );
    assert_eq!(
        attempt.outcome(),
        Outcome::Failed("AI Model Routing can\u{2019}t be reached right now.")
    );
}

#[tokio::test]
async fn any_other_failure_reads_the_same_and_never_shows_routings_words() {
    let message = "panic in striatum::routes at head_choices.rs:218";
    let failures = [
        read(BROCA, Err(refusal(message))).await,
        read(BROCA, Ok(b"{\"result\":".to_vec())).await,
        read(BROCA, Ok(reply_of(&runner_wide("with-tiers")))).await,
        read(BROCA, Ok(synthetic(BROCA, json!([row("a/b", "m", None)])))).await,
    ];
    assert_eq!(
        failures,
        [
            Settled::Failed(Failure::Refused),
            Settled::Failed(Failure::Unreadable),
            Settled::Failed(Failure::OtherRunner),
            Settled::Failed(Failure::NoUsableRows),
        ]
    );
    for failure in failures {
        let attempt = both_orders(failure, Settled::Listed(Vec::new()));
        assert_eq!(attempt.outcome(), Outcome::Failed(UNUSABLE));
    }
    assert_eq!(
        UNUSABLE,
        "AI Model Routing couldn\u{2019}t provide the model list."
    );
}

#[tokio::test]
async fn try_again_starts_over_and_an_earlier_answer_is_dropped() {
    let live = || reply_of(&runner_wide("broca-live-catalog"));
    let mut first = Attempt::start();
    assert!(first.settle(first.id(), BROCA, read(BROCA, Ok(live())).await));
    assert!(first.settle(first.id(), THALAMUS, read(THALAMUS, Err(timed_out())).await));
    assert!(matches!(first.outcome(), Outcome::Partial(_)));
    let picked = first.offer("openai", "gpt-6.1-sol").cloned().unwrap();

    // Try again: a new attempt, with nothing of the first one's list.
    let mut again = Attempt::start();
    assert_ne!(again.id(), first.id());
    assert_eq!(again.outcome(), Outcome::Loading);
    // A late answer for the first attempt doesn't count for the new one.
    assert!(!again.settle(first.id(), BROCA, read(BROCA, Ok(live())).await));
    assert!(again.settle(again.id(), BROCA, read(BROCA, Err(refusal("x"))).await));
    // A second answer for a runner, or one for a runner not asked, is dropped.
    assert!(!again.settle(again.id(), BROCA, read(BROCA, Ok(live())).await));
    assert!(!again.settle(again.id(), "other-runner", Settled::Listed(Vec::new())));
    assert!(again.settle(again.id(), THALAMUS, read(THALAMUS, Err(timed_out())).await));
    assert_eq!(again.outcome(), Outcome::Failed(TIMED_OUT));
    assert!(again.offers().is_empty());
    assert!(again.offer(&picked.provider, &picked.model).is_none());
}

#[tokio::test]
async fn routings_failures_are_told_apart_without_reading_their_words() {
    use crate::wire::head_model::read_choices_typed_using;
    let typed = |reply: Result<Vec<u8>, CallError>| {
        let mut reply = Some(reply);
        read_choices_typed_using(BROCA, None, move |_| {
            std::future::ready(reply.take().unwrap())
        })
    };
    assert!(matches!(
        typed(Err(timed_out())).await,
        Err(ChoicesError::Unreached(_))
    ));
    assert!(matches!(
        typed(Err(unreachable())).await,
        Err(ChoicesError::Unreached(_))
    ));
    assert!(matches!(
        typed(Err(refusal("m"))).await,
        Err(ChoicesError::Refused(body)) if body.message == "m"
    ));
    assert!(matches!(
        typed(Ok(b"[]".to_vec())).await,
        Err(ChoicesError::Unreadable(_))
    ));
    assert!(
        typed(Ok(reply_of(&runner_wide("api-key-alias-only"))))
            .await
            .is_ok()
    );
}

/// A setting for one provider's model shows that provider's part of the
/// list, and says for that part alone whether there is any.
#[tokio::test]
async fn one_providers_models_are_the_attempts_own_and_say_when_there_are_none() {
    let mut attempt = Attempt::start();
    assert_eq!(attempt.outcome_of("a"), Outcome::Loading);
    let models = json!([
        row("b", "org/m:free", None),
        row("a", "one", None),
        row("b", "a", None),
        row("bb", "other", None),
    ]);
    let broca = read(BROCA, Ok(synthetic(BROCA, models))).await;
    let id = attempt.id();
    assert!(attempt.settle(id, BROCA, broca.clone()));
    let mut partial = attempt.clone();
    let none = Settled::Listed(Vec::new());
    assert!(attempt.settle(id, THALAMUS, none));
    let models = |offers: &[Offer]| {
        offers
            .iter()
            .map(|offer| offer.model.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(models(attempt.offers_of("b")), ["a", "org/m:free"]);
    assert_eq!(models(attempt.offers_of("a")), ["one"]);
    let Outcome::Listed(listed) = attempt.outcome_of("b") else {
        panic!("b has models");
    };
    assert_eq!(listed.len(), 2);
    assert_eq!(attempt.outcome_of("c"), Outcome::NoModels);
    // With an answer missing, a provider without models may still have some.
    let failed = read(THALAMUS, Err(timed_out())).await;
    assert!(partial.settle(id, THALAMUS, failed));
    assert!(matches!(partial.outcome_of("b"), Outcome::Partial(_)));
    assert_eq!(partial.outcome_of("c"), Outcome::Failed(TIMED_OUT));
}
