//! The model of an import's Fonso with its effort and its speed.

use serde_json::json;

use super::super::launch::launch;
use super::super::no_model;
use super::super::programs::{Missing, Stands};
use super::super::review;
use super::walk_tests::{in_home, nothing_known, registry, walk_scan};
use super::*;
use crate::wire::harness_programs::Programs;
use crate::wire::import_run::{KNOWLEDGE_ONLY, MODEL_SERVICE_TIER};

fn list(efforts: &[&str], tiers: &[&str], speeds: bool) -> Models {
    let choices = crate::wire::head_model::choices(
        &serde_json::to_vec(&json!({"result": {
            "catalog_version": "2", "runner_module": "thalamus-harness", "models": [
                {"provider": "anthropic", "model": "claude-opus-5-5", "variants": efforts,
                 "service_tiers": tiers},
                {"provider": "openai", "model": "gpt-5", "service_tiers": ["standard"]}
            ],
        }}))
        .unwrap(),
    )
    .unwrap();
    Models::from([("opencode2".to_owned(), ModelList::read(choices, speeds))])
}

fn high(speed: Option<&str>) -> Selection {
    Selection {
        variant: Some("high".into()),
        service_tier: speed.map(str::to_owned),
        ..Selection::plain("anthropic", "claude-opus-5-5")
    }
}

const TIERS: &[&str] = &["standard", "fast"];

#[test]
fn an_import_sends_the_exact_pick_and_waits_for_another_once_it_isnt_offered() {
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let mut setup = in_home(&groups, &scan);
    let models = list(&["low", "high"], TIERS, true);
    let names = Default::default();
    let missing = Missing::default();
    let programs = Programs::default();
    let fresh = Default::default();
    let stands = Stands {
        programs: &programs,
        missing: &missing,
        fresh: &fresh,
    };
    let picked = high(Some("fast"));
    let one = &mut setup.projects[0].alfonsos[0];
    assert!(setup::pick(&models, one, &picked));
    let sent = |setup: &Setup, models: &Models| {
        let sent = launch(setup, &groups, &registry(), models, || "k".into(), "x")?;
        Some(sent.start().params()["projects"].clone())
    };
    let projects = sent(&setup, &models).unwrap();
    assert_eq!(
        projects[0]["head"]["model"],
        json!({"provider": "anthropic", "model": "claude-opus-5-5", "variant": "high",
               "service_tier": "fast"})
    );
    // One nobody picked names the model alone.
    assert_eq!(
        projects[1]["head"]["model"],
        json!({"provider": "anthropic", "model": "claude-opus-5-5"})
    );
    let says = |setup: &Setup, models: &Models| {
        let label = setup::model_label(models, &setup.projects[0].alfonsos[0], &names);
        label.map(|label| label.name)
    };
    let line = "Claude Opus 5.5 \u{b7} High \u{b7} Fast";
    assert_eq!(says(&setup, &models).as_deref(), Some(line));
    let cards = review::cards(&setup, &groups, &known, &models, &names);
    assert_eq!(cards[0].lines[0].runs, format!("OpenCode 2 \u{b7} {line}"));
    assert_eq!(review::no_model_words(&setup, &models, stands), None);

    // More to choose from changes nothing; less asks the person again.
    let more = list(&["low", "high", "max"], TIERS, true);
    assert_eq!(says(&setup, &more).as_deref(), Some(line));
    for less in [
        list(&["low"], TIERS, true),
        list(&["low", "high"], &["standard"], true),
        list(&["low", "high"], TIERS, false),
    ] {
        let project = &setup.projects[0];
        assert!(setup::has_to_choose(&less, &project.alfonsos[0]));
        assert_eq!(says(&setup, &less), None);
        assert_eq!(sent(&setup, &less), None);
        assert!(no_model::on_page(project, &less, stands).is_empty());
        assert!(no_model::unmet(project, &less).is_empty());
        assert_eq!(
            review::no_model_words(&setup, &less, stands).as_deref(),
            Some("Pick a model for Notes.")
        );
        let mut again = project.alfonsos[0].clone();
        assert!(!setup::pick(&less, &mut again, &picked), "an old picker's");
        assert!(setup::pick(
            &less,
            &mut again,
            &Selection::plain("openai", "gpt-5")
        ));
    }
    // An empty list has nothing to choose from: the page says why instead.
    let empty = Models::from([("opencode2".to_owned(), ModelList::EMPTY)]);
    assert!(!setup::has_to_choose(
        &empty,
        &setup.projects[0].alfonsos[0]
    ));
}

#[test]
fn a_speed_is_offered_only_where_the_import_takes_one() {
    let declares = |what: &str| {
        serde_json::from_value(json!({"generation": 1, "modules": [{
            "module_id": "prefrontal", "roles": [], "control_ops": [],
            "capabilities": {"provides": [what]},
        }]}))
        .unwrap()
    };
    assert!(setup::speeds_offered(&declares(MODEL_SERVICE_TIER)));
    assert!(!setup::speeds_offered(&declares(KNOWLEDGE_ONLY)));
    let one = |models: &Models| {
        let ModelList::Read(_) = &models["opencode2"] else {
            panic!("a list")
        };
        let alfonso = Alfonso {
            chat: ChatRef {
                harness: "opencode2".into(),
                session: "s".into(),
            },
            name: String::new(),
            model: None,
            avatar: avatar(),
        };
        let choice = &setup::offers(models, &alfonso).unwrap().models[0];
        (choice.variants.clone(), choice.service_tiers.clone())
    };
    let words = |list: &[&str]| -> Vec<String> { list.iter().map(|one| (*one).into()).collect() };
    let efforts = &["low", "high"];
    assert_eq!(
        one(&list(efforts, TIERS, true)),
        (words(efforts), words(TIERS))
    );
    assert_eq!(
        one(&list(efforts, TIERS, false)),
        (words(efforts), words(&["standard"]))
    );
}

/// A free model is the person's to pick, never one a Fonso starts on by itself,
/// and while a list has no other the page looks again for more.
#[test]
fn a_free_model_is_never_taken_for_the_person() {
    let read = |billed: &[(&str, &str)]| {
        let models: Vec<_> = billed
            .iter()
            .map(|(model, billing)| {
                json!({"provider": "opencode", "model": model, "billing": billing,
                       "service_tiers": ["standard"]})
            })
            .collect();
        let body = json!({"result": {
            "catalog_version": "2", "runner_module": "thalamus-harness", "models": models,
        }});
        let choices = crate::wire::head_model::choices(&serde_json::to_vec(&body).unwrap());
        let list = ModelList::read(choices.unwrap(), false);
        Models::from([("opencode2".to_owned(), list)])
    };
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let mut setup = in_home(&groups, &scan);
    let starts = |models: &Models, one: &Alfonso| setup::model(models, one).map(|one| one.model);
    let one = &setup.projects[0].alfonsos[0];
    let all = [
        ("a-free", "free"),
        ("b-paid", "per_token"),
        ("c-plan", "subscription"),
    ];
    assert_eq!(starts(&read(&all), one).as_deref(), Some("c-plan"));
    assert_eq!(starts(&read(&all[..2]), one).as_deref(), Some("b-paid"));

    let free = read(&all[..1]);
    assert_eq!(starts(&free, one), None);
    assert!(setup::has_to_choose(&free, one));
    assert_eq!(no_model::unmet(&setup.projects[0], &free), ["opencode2"]);
    assert!(launch(&setup, &groups, &registry(), &free, || "k".into(), "x").is_none());
    let one = &mut setup.projects[0].alfonsos[0];
    assert!(setup::pick(
        &free,
        one,
        &Selection::plain("opencode", "a-free")
    ));
    assert_eq!(starts(&free, one).as_deref(), Some("a-free"));
    assert!(no_model::unmet(&setup.projects[0], &free).is_empty());
}
