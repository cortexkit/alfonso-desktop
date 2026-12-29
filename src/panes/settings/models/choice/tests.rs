use alfonso_core::panes::model_dialog::Place;
use alfonso_core::panes::settings::editing::model_keys::Restriction;
use alfonso_core::panes::settings::models::kinds::Kind;
use alfonso_core::panes::settings::models::{Failure, Offer, Outcome, Settled};
use alfonso_core::wire::head_model::Billing;
use alfonso_core::wire::model_names::{ModelName, Names};

use super::Choice;

fn offer(provider: &str, model: &str, billing: Billing) -> Offer {
    Offer {
        provider: provider.into(),
        model: model.into(),
        billing,
        title: None,
    }
}

/// A choice whose attempt settled with `broca` listing `offers` and the
/// other runner listing nothing, with the setting's `rules` applied.
fn listed(offers: Vec<Offer>, rules: &[Option<Restriction>]) -> Choice {
    let mut choice = Choice::new(Kind::Any);
    let attempt = choice.attempt();
    assert!(choice.take(attempt, "broca", Settled::Listed(offers)));
    assert!(choice.take(attempt, "thalamus-harness", Settled::Listed(Vec::new())));
    let names = Names::new();
    choice.refilter(&names);
    let rules = if rules.is_empty() {
        vec![None; choice.offers().len()]
    } else {
        rules.to_vec()
    };
    choice.apply_rules(rules);
    choice
}

fn picked(choice: &Choice) -> Option<String> {
    choice.picked().map(Offer::value)
}

fn sample() -> Vec<Offer> {
    vec![
        offer("anthropic", "claude-sonnet-5", Billing::Subscription),
        offer("openai", "gpt-5.5", Billing::Subscription),
        offer("openai", "openai/gpt-5.5", Billing::Unknown),
        offer("openrouter", "vendor/paid", Billing::PayPerToken),
    ]
}

/// A choice opens with nothing picked, even once the list is in, and the
/// arrows pick only models the setting can take, stopping at either end.
#[test]
fn settings_model_choice_starts_with_no_pick_and_steps_over_refused_models() {
    let mut choice = listed(
        sample(),
        &[
            Some(Restriction::AlreadySet),
            None,
            Some(Restriction::NotAllowed),
            None,
        ],
    );
    assert_eq!(picked(&choice), None, "nothing is picked for the person");
    assert!(!choice.pick("anthropic", "claude-sonnet-5"), "already set");
    assert!(!choice.pick("openai", "openai/gpt-5.5"), "not allowed here");
    assert!(choice.step(1));
    assert_eq!(picked(&choice).as_deref(), Some("openai/gpt-5.5"));
    assert!(!choice.step(1), "the paid model is out of sight");
    assert!(!choice.step(-1), "the refused models are stepped over");
    assert_eq!(picked(&choice).as_deref(), Some("openai/gpt-5.5"));
}

/// The two pairs whose ids the catalog would share stay two models, each
/// written as its own provider, a slash and its model unchanged.
#[test]
fn settings_model_choice_keeps_exact_pairs_apart() {
    let mut choice = listed(sample(), &[]);
    assert!(choice.pick("openai", "openai/gpt-5.5"));
    assert_eq!(picked(&choice).as_deref(), Some("openai/openai/gpt-5.5"));
    assert!(choice.pick("openai", "gpt-5.5"));
    assert_eq!(picked(&choice).as_deref(), Some("openai/gpt-5.5"));
    assert_eq!(
        choice.offers()[1].name_id(),
        choice.offers()[2].name_id(),
        "the names catalog shares one id for both"
    );
}

/// A search, the provider shown or the pay-per-token switch that hides the
/// pick drops it, and nothing else is picked in its place; each counts as
/// a change a held press must not cross.
#[test]
fn settings_model_choice_drops_a_pick_a_filter_hides() {
    let mut choice = listed(sample(), &[]);
    choice.pick("openai", "gpt-5.5");
    let before = choice.generation();
    assert!(choice.find("claude"));
    assert_eq!(picked(&choice), None);
    assert!(choice.generation() > before);
    assert!(choice.find(""));
    assert_eq!(
        picked(&choice),
        None,
        "clearing the search brings no pick back"
    );

    choice.pick("openai", "gpt-5.5");
    assert!(choice.show_provider(Some("anthropic")));
    assert_eq!(picked(&choice), None);
    assert!(choice.show_provider(None));

    assert!(!choice.paid_shown(), "paid models start hidden");
    assert!(choice.show_paid(true));
    assert!(choice.pick("openrouter", "vendor/paid"));
    assert!(choice.show_paid(false));
    assert_eq!(picked(&choice), None);
}

/// Paid models show from the start when every model is paid, so the list
/// is never empty for that alone.
#[test]
fn settings_model_choice_shows_paid_models_when_every_model_is_paid() {
    let choice = listed(
        vec![
            offer("a", "one", Billing::PayPerToken),
            offer("b", "two", Billing::PayPerToken),
        ],
        &[],
    );
    assert!(choice.paid_shown());
    assert_eq!(choice.shown().len(), 2);
}

/// A search matches a model's exact id, its provider, its model and its
/// name once the catalog names it. A name that arrives keeps the words
/// typed and the pick.
#[test]
fn settings_model_choice_searches_exact_ids_and_names_and_keeps_the_pick() {
    let mut names = Names::new();
    let mut choice = listed(sample(), &[]);
    choice.find("openai/gpt-5");
    assert_eq!(choice.shown().len(), 2, "both exact ids hold the words");
    choice.pick("openai", "openai/gpt-5.5");
    choice.find("sonnet");
    assert_eq!(picked(&choice), None);
    choice.find("gpt");
    choice.pick("openai", "gpt-5.5");
    names.insert(
        "anthropic/claude-sonnet-5".into(),
        Some(ModelName {
            name: "GPT-like Sonnet".into(),
            provider: None,
            variant: None,
        }),
    );
    let before = choice.generation();
    assert!(choice.refilter(&names), "the named model now matches");
    assert_eq!(choice.query(), "gpt");
    assert_eq!(picked(&choice).as_deref(), Some("openai/gpt-5.5"));
    assert_eq!(
        choice.generation(),
        before,
        "a name is no change to a press"
    );
}

/// Nothing is offered before both runners answer. Try again discards the
/// list and the pick, and an answer for the earlier attempt is dropped.
#[test]
fn settings_model_choice_try_again_discards_the_earlier_attempt() {
    let names = Names::new();
    let mut choice = Choice::new(Kind::Any);
    let first = choice.attempt();
    choice.take(first, "broca", Settled::Listed(sample()));
    assert_eq!(choice.outcome(), Outcome::Loading);
    assert!(!choice.step(1), "nothing to pick while loading");
    choice.take(first, "thalamus-harness", Settled::Failed(Failure::Refused));
    choice.refilter(&names);
    choice.apply_rules(vec![None; 4]);
    assert!(matches!(choice.outcome(), Outcome::Partial(_)));
    assert!(choice.pick("openai", "gpt-5.5"));
    choice.try_again();
    assert_ne!(choice.attempt(), first);
    assert_eq!(picked(&choice), None);
    assert!(choice.offers().is_empty());
    assert!(
        !choice.take(first, "broca", Settled::Listed(sample())),
        "an earlier attempt's answer counts for nothing"
    );
    let second = choice.attempt();
    choice.take(second, "broca", Settled::Failed(Failure::Unreadable));
    choice.take(
        second,
        "thalamus-harness",
        Settled::Failed(Failure::Refused),
    );
    choice.refilter(&names);
    assert!(matches!(choice.outcome(), Outcome::Failed(_)));
    assert!(choice.offers().is_empty() && choice.shown().is_empty());
    assert!(!choice.pick("openai", "gpt-5.5"));
}

/// A setting's own models are there at once, in the order its schema lists
/// them under each provider, by its titles, with nothing said of billing and
/// no switch. Routing's answers for the attempt change none of it.
#[test]
fn settings_model_choice_offers_a_settings_own_list_as_it_is_written() {
    let titled = |provider: &str, model: &str, title: &str| Offer {
        title: Some(title.into()),
        ..offer(provider, model, Billing::Unknown)
    };
    let own = vec![
        titled("openai", "z", "Zeta (default)"),
        titled("google", "b", "Beta"),
        titled("openai", "a", "Alpha"),
    ];
    let mut choice = Choice::new(Kind::Closed(own.clone()));
    assert!(!choice.waiting(), "nothing is asked for");
    assert!(matches!(choice.outcome(), Outcome::Listed(offers) if offers == own));
    assert!(!choice.priced());
    let names = Names::from([(
        own[0].name_id(),
        Some(ModelName {
            name: "The catalog's name".into(),
            provider: None,
            variant: None,
        }),
    )]);
    choice.refilter(&names);
    choice.apply_rules(vec![None; 3]);
    let lines: Vec<String> = (0..choice.line_count())
        .map(|line| match choice.group(line) {
            Some(group) => format!("# {}", group.spoken()),
            None => {
                let Some(Place::Model(at)) = choice.place(line) else {
                    panic!("line {line} is a heading or a model");
                };
                choice.label(at).unwrap().1.to_owned()
            }
        })
        .collect();
    assert_eq!(
        lines,
        ["# OpenAI", "Zeta (default)", "Alpha", "# Google", "Beta"]
    );
    assert!(choice.find("beta"));
    assert!(choice.step(1));
    assert_eq!(choice.picked_value().as_deref(), Some("google/b"));
}

/// One provider's models alone are offered, and the pick is stored by its id
/// without the provider. Another provider's model with the same id is never
/// taken for it.
#[test]
fn settings_model_choice_for_one_provider_stores_the_id_alone() {
    let mut choice = Choice::new(Kind::Of("b".into()));
    assert!(choice.waiting());
    let attempt = choice.attempt();
    let listed = vec![
        offer("a", "org/m:free", Billing::Subscription),
        offer("b", "org/m:free", Billing::PayPerToken),
    ];
    assert!(choice.take(attempt, "broca", Settled::Listed(listed)));
    assert!(choice.take(attempt, "thalamus-harness", Settled::Listed(Vec::new())));
    choice.refilter(&Names::new());
    assert_eq!(choice.values(), ["org/m:free"]);
    assert!(choice.paid_shown(), "every one of them is paid");
    choice.apply_rules(vec![None]);
    assert!(!choice.pick("a", "org/m:free"));
    assert!(choice.pick("b", "org/m:free"));
    assert_eq!(choice.picked_value().as_deref(), Some("org/m:free"));
    let none = Choice::new(Kind::Of("c".into()));
    assert!(none.offers().is_empty());
}
