use crate::wire::harness_switch::{CLAUDE_CODE, MODEL_RUNNER, OPENCODE};
use serde_json::{Value, json};

use super::proposal::{self, Card, Followed, Offer, Stage};
use super::*;
use crate::panes::private_personas::tests as private;
use crate::wire::asks::Refused;
use crate::wire::hire::{Answer, Decision, Outcome, Proposed};

const SAMPLES: &str = include_str!("../../../../../fixtures/hire-app-v1/samples.json");

fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples[name].clone()
}

fn reef(placement: Placement) -> Place {
    Place {
        head: matches!(placement, Placement::Hire { .. }).then(|| Head {
            id: "agent_00000002".into(),
            name: "head".into(),
        }),
        placement,
        name: "reef".into(),
        folder: None,
        folders: Folders::one("/work/hire-app/project"),
    }
}

#[test]
fn empty_model_reasons_in_hire_use_the_selected_program_and_computer() {
    for (choices, open) in crate::panes::empty_models::examples() {
        let mut form = Form::new(
            reef(Placement::Head {
                project: "reef".into(),
            }),
            0,
            None,
        );
        form.resume_models();
        assert!(form.empty_models(None).is_none());
        let harness = form.harness();
        let reason = choices.empty_reason.clone();
        form.finish_models(harness, Ok(choices));
        assert_eq!(form.empty_models(None).unwrap().open, open);
        let there = form.empty_models(Some("Birch")).unwrap();
        assert_eq!(there.open, None);
        assert_eq!(
            there.words.contains("Birch"),
            reason != Some(crate::wire::head_model::EmptyReason::ListPending)
        );
    }
}

/// Once the person answered the request, routing may offer models. Every list
/// that was empty over it is read again when its program is picked, and says
/// what it said until its new answer comes.
#[test]
fn lists_empty_over_withheld_keys_are_read_again_without_going_away() {
    use crate::wire::head_model::EmptyReason;
    let withheld = || {
        let examples = crate::panes::empty_models::examples();
        let mut lists = examples.into_iter().map(|(list, _)| list);
        lists
            .find(|list| matches!(list.empty_reason, Some(EmptyReason::KeysWithheld(_))))
            .unwrap()
    };
    let mut form = filled(Placement::Head {
        project: "reef".into(),
    });
    // The person came back to the form, which keeps the program they had then.
    form.resume_models();
    let first = form.harness();
    let other = HARNESSES.iter().position(|one| *one != first).unwrap();
    for harness in [first, HARNESSES[other]] {
        form.start_models(harness);
        form.finish_models(harness, Ok(withheld()));
    }
    let said = form.empty_models(None).unwrap();
    assert!(!said.withheld.is_empty());
    assert_eq!(form.models_due(), None);

    form.reread_withheld_models();
    assert_eq!(form.models_due(), Some(first));
    form.start_models(first);
    assert_eq!(form.models_due(), None, "it is read once");
    assert_eq!(form.empty_models(None).unwrap(), said, "it still says so");
    form.finish_models(first, models(&[("openai", "gpt-6-astra")]));
    assert!(form.empty_models(None).is_none());

    form.pick_harness(other);
    assert_eq!(form.models_due(), Some(HARNESSES[other]));
}

/// A key that was added on another page lets programs run models that had none
/// before, also those that weren't picked when the person left.
#[test]
fn a_form_opened_again_reads_the_models_of_every_program_anew() {
    let mut form = filled(Placement::Head {
        project: "reef".into(),
    });
    let opencode = form.harness();
    let runner = HARNESSES.iter().find(|one| **one != opencode).unwrap();
    let (none, _) = crate::panes::empty_models::examples()
        .into_iter()
        .next()
        .unwrap();
    form.start_models(runner);
    form.finish_models(runner, Ok(none));

    form.resume_models();
    assert_eq!(form.models_due(), Some(opencode));
    form.start_models(opencode);
    form.finish_models(opencode, models(&[("openai", "gpt-6-astra")]));
    form.pick_harness(HARNESSES.iter().position(|one| one == runner).unwrap());
    assert!(
        form.empty_models(None).is_none(),
        "an answer from before the key"
    );
    assert_eq!(form.models_due(), Some(*runner));
}

fn personas() -> Result<PersonaChoices, Failure> {
    let reply = serde_json::to_vec(&case("persona-choices-before-hire")["reply"]).unwrap();
    crate::wire::agent_details::persona_choices_reply(Ok(reply))
}

fn models(list: &[(&str, &str)]) -> Result<Choices, String> {
    let models: Vec<_> = list
        .iter()
        .map(|(provider, model)| {
            json!({"provider": provider, "model": model, "service_tiers": ["standard"]})
        })
        .collect();
    let body = json!({"result": {"catalog_version": "1", "runner_module": "thalamus-harness", "models": models}});
    crate::wire::head_model::choices(&serde_json::to_vec(&body).unwrap())
}

fn filled(placement: Placement) -> Form {
    let mut form = Form::new(reef(placement), 0, None);
    form.finish_personas(personas());
    assert_eq!(form.models_due(), Some(OPENCODE));
    form.start_models(OPENCODE);
    form.finish_models(
        OPENCODE,
        models(&[("anthropic", "claude-opus-4-7"), ("openai", "gpt-5")]),
    );
    form
}

fn glm_efforts(default: &str) -> Choices {
    crate::wire::head_model::choices(
        json!({"result": {"catalog_version":"1", "runner_module":"thalamus-harness", "models": [
            {"provider":"zai", "model":"glm-5.3", "service_tiers":["standard"],
             "variants":["low", "high"], "default_variant":default}
        ]}})
        .to_string()
        .as_bytes(),
    )
    .unwrap()
}

#[test]
fn recommended_effort_follows_the_program_and_computer_in_new_fonso() {
    let mut form = Form::new(Place::cto("workspace", "Work", None), 0, None);
    let effort = |form: &Form| form.model().unwrap().variant;
    assert!(form.finish_models(OPENCODE, Ok(glm_efforts("high"))));
    assert_eq!(effort(&form).as_deref(), Some("high"));
    assert!(form.pick_harness(1));
    assert_eq!(form.models_due(), Some(CLAUDE_CODE));
    assert!(form.finish_models(CLAUDE_CODE, Ok(glm_efforts("low"))));
    assert_eq!(effort(&form).as_deref(), Some("low"));
    assert!(form.pick_harness(0));
    assert_eq!(form.models_due(), Some(OPENCODE));
    assert!(form.finish_models(OPENCODE, Ok(glm_efforts("unsupported"))));
    assert_eq!(effort(&form), None);
    form.go_there(Some("Studio"), 0, None);
    assert_eq!(form.models_due(), Some(OPENCODE));
    form.start_models(OPENCODE);
    assert!(form.finish_models(OPENCODE, Ok(glm_efforts("high"))));
    assert_eq!(effort(&form).as_deref(), Some("high"));
}

#[test]
fn recommended_effort_does_not_replace_picked_inherited_or_saved_effort() {
    let form = |model| Form::new(Place::cto("workspace", "Work", None), 0, model);
    let low = Selection {
        variant: Some("low".into()),
        ..Selection::plain("zai", "glm-5.3")
    };
    let mut manual = form(None);
    assert!(manual.finish_models(OPENCODE, Ok(glm_efforts("low"))));
    assert!(manual.pick_selection(&low));
    let saved = manual.choices_for_restart();
    let mut restored = form(None);
    assert!(restored.resume_choices(saved));
    for mut form in [manual, restored, form(Some(low.clone()))] {
        assert!(form.finish_models(OPENCODE, Ok(glm_efforts("high"))));
        assert_eq!(form.model(), Some(low.clone()));
    }
}

#[test]
fn a_new_form_waits_for_the_default_and_ignores_the_retired_id() {
    let place = reef(Placement::Head {
        project: "p".into(),
    });
    let mut form = Form::new(place, 0, None);
    assert!(form.persona().is_none());
    assert_eq!(form.blocked("Issues", "reef"), Some(READING_PERSONAS));
    let read = json!({"result": {"choices": [
        {"id":"alfonso", "title":"Old head", "description":"", "selectable":true, "default":false, "source":{"kind":"builtin"}},
        {"id":"unavailable", "title":"Unavailable", "description":"", "selectable":false, "default":true, "source":{"kind":"builtin"}},
        {"id":"new-default", "title":"New default", "description":"", "selectable":true, "default":true, "source":{"kind":"builtin"}}
    ]}});
    form.finish_personas(crate::wire::agent_details::persona_choices_reply(Ok(read
        .to_string()
        .into_bytes())));
    assert_eq!(
        form.persona().unwrap().persona.id,
        "new-default",
        "the form must follow the selectable default from Prefrontal"
    );
}

#[test]
fn a_new_form_without_a_default_picks_the_first_hireable_choice() {
    let mut form = Form::new(
        reef(Placement::Head {
            project: "p".into(),
        }),
        0,
        None,
    );
    let read = json!({"result": {"choices": [
        {"id":"unavailable", "title":"Unavailable", "description":"", "selectable":false, "source":{"kind":"builtin"}},
        {"id":"first-pick", "title":"First pick", "description":"", "selectable":true, "source":{"kind":"builtin"}},
        {"id":"alfonso", "title":"Old head", "description":"", "selectable":true, "source":{"kind":"builtin"}}
    ]}});
    form.finish_personas(crate::wire::agent_details::persona_choices_reply(Ok(read
        .to_string()
        .into_bytes())));
    assert_eq!(form.persona().unwrap().persona.id, "first-pick");
}

#[test]
fn a_project_offers_a_hire_under_its_head_or_its_head_and_a_workspace_its_cto() {
    let head = Head {
        id: "h".into(),
        name: "Mae".into(),
    };
    let under = Place::project("mc", "phrasebook", Some(head), Folders::Reading);
    assert_eq!(
        under.placement,
        Placement::Hire {
            project: "mc".into()
        }
    );
    assert_eq!(subtitle(&under), "Into phrasebook · reports to Mae");
    let first = Place::project("mc", "phrasebook", None, Folders::Reading);
    assert_eq!(
        first.placement,
        Placement::Head {
            project: "mc".into()
        }
    );
    assert_eq!(subtitle(&first), "Head of phrasebook · reports to you");
    let cto = Place::cto("ck", "Bakehouse", Some("~/Work".into()));
    assert_eq!(title(&cto.placement), "Hire a workspace head");
    // Whom a workspace head reports to has its own row, so the subtitle
    // says only where it goes.
    assert_eq!(subtitle(&cto), "On the Bakehouse workspace");
    assert!(cto_blocked(true, true).is_none());
    assert!(cto_blocked(true, false).is_some() && cto_blocked(false, true).is_some());
}

#[test]
fn a_form_filled_in_once_hires_with_exactly_the_sampled_request() {
    let purpose = "Triage new GitHub issues for this project.";
    for (name, placement, purpose) in [
        (
            "hire-supervised-resumed",
            Placement::Hire {
                project: "project-reef".into(),
            },
            purpose,
        ),
        (
            "hire-project-head",
            Placement::Head {
                project: "project-reef".into(),
            },
            purpose,
        ),
        (
            "hire-workspace-head",
            Placement::Cto {
                workspace: "workspace-ocean".into(),
                reports_to: None,
            },
            "",
        ),
        (
            "hire-workspace-head-under-supervisor",
            Placement::Cto {
                workspace: "workspace-ocean".into(),
                reports_to: None,
            },
            purpose,
        ),
    ] {
        let mut form = filled(placement);
        let mut sampled = super::start_tests::sent_for(name);
        // A project head's hire names the folder its chat starts in too, as
        // `agent.hire` takes for either project placement; the sample of a
        // head's hire was recorded without one.
        if name == "hire-project-head" {
            sampled["start_folder"] = json!("/work/hire-app/project");
        }
        // A workspace head's persona can be changed, as the sample's is.
        let persona = sampled["persona"]["package"].as_str().unwrap();
        if let Some(at) = form
            .persona_rows()
            .iter()
            .find(|(_, choice, _)| choice.persona.id == persona)
            .map(|(at, ..)| *at)
        {
            form.pick_persona(PersonaAt::Choice(at));
        }
        if let Some(head) = sampled["placement"]["reports_to"].as_str() {
            assert!(form.pick_reports_to(Some(Head {
                id: head.into(),
                name: "workspace-head".into(),
            })));
        }
        let key = sampled["request_key"].as_str().unwrap().to_owned();
        let typed = sampled["name"].as_str().unwrap();
        let (operation, request, hired) = form
            .request(purpose, typed, || key.clone())
            .unwrap_or_else(|| panic!("{name}: {:?}", form.blocked(purpose, typed)));
        assert_eq!(request.params(), &sampled, "{name}");
        assert_eq!(hired, typed);
        assert_eq!(operation.kind, "agent.hire");
        assert_eq!(operation.target, key);
    }
}

#[test]
fn every_row_but_the_purpose_starts_filled_and_a_workspace_head_is_named_by_the_person() {
    let form = filled(Placement::Hire {
        project: "p".into(),
    });
    assert_eq!(
        form.persona().unwrap().persona.id,
        "@cortexkit/persona-swe-head"
    );
    assert_eq!(form.model().unwrap().model, "claude-opus-4-7");
    assert_eq!(
        form.blocked("", "head-2"),
        Some("Say what it is in charge of.")
    );
    assert_eq!(form.blocked("Issues", "head-2"), None);
    assert_eq!(
        form.blocked(&"a".repeat(501), "head-2"),
        Some(PURPOSE_TOO_LONG)
    );
    assert!(form.blocked("Issues", "").is_some());
    assert!(form.blocked("Issues", &"n".repeat(25)).is_some());

    let mut head = filled(Placement::Cto {
        workspace: "w".into(),
        reports_to: None,
    });
    let choices: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-persona-v1/choices-without-agent.json"
    ))
    .unwrap();
    head.finish_personas(crate::wire::agent_details::persona_choices_reply(Ok(
        choices["reply"].to_string().into_bytes(),
    )));
    assert_eq!(head.persona().unwrap().persona.id, "swe-head");
    assert!(persona_line(head.persona().unwrap()).ends_with("Built in."));
    assert!(head.pick_persona(PersonaAt::Choice(1)));
    assert_eq!(head.persona().unwrap().persona.id, "@example/persona");
    // Its name starts empty, and Hire waits for one; its purpose may stay
    // empty.
    let name = first_name(&head.place, &[]);
    assert_eq!(name, "");
    assert_eq!(
        head.blocked("", &name),
        Some("Give it a name of 1 to 24 characters.")
    );
    assert!(head.request("", &name, || "key".into()).is_none());
    assert_eq!(head.blocked("", "Juno"), None);

    // Until the personas are read there is nothing to hire with.
    let waiting = Form::new(
        reef(Placement::Head {
            project: "p".into(),
        }),
        0,
        None,
    );
    assert_eq!(waiting.blocked("Issues", "reef"), Some(READING_PERSONAS));
}

#[test]
fn the_form_starts_on_the_heads_harness_and_model_when_it_can() {
    assert_eq!(first_harness(Some(MODEL_RUNNER)), 2);
    assert_eq!(first_harness(Some("pi")), 0);
    assert_eq!(first_harness(None), 0);
    let wanted = Selection::plain("openai", "gpt-5");
    let mut form = Form::new(
        reef(Placement::Head {
            project: "p".into(),
        }),
        1,
        Some(wanted),
    );
    assert_eq!(form.harness(), CLAUDE_CODE);
    form.finish_models(
        CLAUDE_CODE,
        models(&[("anthropic", "claude-opus-4-7"), ("openai", "gpt-5")]),
    );
    assert_eq!(form.model().unwrap().model, "gpt-5");
    // Another harness's list is read when it is picked, once.
    assert!(form.pick_harness(2));
    assert_eq!(form.models_due(), Some(MODEL_RUNNER));
    assert_eq!(form.model(), None);
    assert!(form.models_notice().is_some());
    // The model the form started with belonged to the harness it started on:
    // another harness starts on its own first model, even when it also
    // offers that one.
    form.finish_models(
        MODEL_RUNNER,
        models(&[("anthropic", "claude-opus-4-7"), ("openai", "gpt-5")]),
    );
    assert_eq!(form.model().unwrap().model, "claude-opus-4-7");
    assert!(form.pick_harness(1));
    assert_eq!(form.models_due(), Some(CLAUDE_CODE));
    form.finish_models(
        CLAUDE_CODE,
        models(&[("anthropic", "claude-opus-4-7"), ("openai", "gpt-5")]),
    );
    assert_eq!(form.model().unwrap().model, "claude-opus-4-7");
    assert_eq!(
        form.harness_rows(),
        ["OpenCode 2", "Claude Code", "Model Runner"]
    );
}

/// A draft made before the program list arrives has no choice to restore.
#[test]
fn the_initial_program_survives_empty_models_and_a_restored_draft() {
    let new = || {
        Form::new(
            reef(Placement::Head {
                project: "p".into(),
            }),
            0,
            None,
        )
    };
    let mut form = new();
    form.begin_program(false);
    assert_eq!(form.models_due(), None);
    let mut restored = new();
    assert!(restored.resume_choices(form.choices_for_restart()));
    assert!(restored.waiting_for_program());
    assert!(restored.start_program(Some(MODEL_RUNNER)));
    restored.finish_models(MODEL_RUNNER, models(&[]));
    assert_eq!(restored.harness(), MODEL_RUNNER);
    assert_eq!(restored.models_due(), None);
    assert!(!restored.start_program(Some(OPENCODE)));
    let mut saved = new();
    assert!(saved.resume_choices(restored.choices_for_restart()));
    assert!(!saved.start_program(Some(CLAUDE_CODE)));
    assert_eq!(saved.harness(), MODEL_RUNNER);
    let mut inherited = new();
    inherited.begin_program(true);
    inherited.finish_models(OPENCODE, models(&[]));
    assert!(!inherited.start_program(Some(MODEL_RUNNER)));
    assert_eq!(inherited.harness(), OPENCODE);
}

/// Without a program list, the form still checks the model lists in turn.
#[test]
fn a_harness_with_no_model_is_left_until_the_person_picks_one() {
    let form = || {
        Form::new(
            reef(Placement::Head {
                project: "p".into(),
            }),
            0,
            None,
        )
    };
    let some = || models(&[("anthropic", "claude-opus-4-7")]);
    let mut new_computer = form();
    for (empty, next) in [(OPENCODE, CLAUDE_CODE), (CLAUDE_CODE, MODEL_RUNNER)] {
        assert_eq!(new_computer.harness(), empty);
        new_computer.finish_models(empty, models(&[]));
        assert_eq!(new_computer.harness(), next);
        assert_eq!(new_computer.models_due(), Some(next));
    }
    new_computer.finish_models(MODEL_RUNNER, some());
    assert_eq!(new_computer.harness(), MODEL_RUNNER);
    assert!(new_computer.model().is_some());

    // With no model anywhere it is back where it started, and says so.
    let mut nowhere = form();
    for harness in HARNESSES {
        nowhere.finish_models(harness, models(&[]));
    }
    assert_eq!(nowhere.harness(), OPENCODE);
    assert_eq!(nowhere.models_due(), None);
    assert_eq!(
        nowhere.models_notice(),
        Some(("No model is offered here.", false))
    );

    // A picked harness stays, and so does one whose list couldn't be read.
    let mut picked = form();
    assert!(picked.pick_harness(1));
    picked.finish_models(CLAUDE_CODE, models(&[]));
    assert_eq!(picked.harness(), CLAUDE_CODE);
    let mut failed = form();
    failed.finish_models(OPENCODE, Err("It didn\u{2019}t answer.".into()));
    assert_eq!(failed.harness(), OPENCODE);
}

/// Routing's list with each model's billing as routing marks it.
fn billed(list: &[(&str, &str, &str)]) -> Result<Choices, String> {
    let models: Vec<_> = list
        .iter()
        .map(|(provider, model, billing)| {
            json!({"provider": provider, "model": model, "service_tiers": ["standard"],
                "billing": billing, "pin_only": *billing == "per_token"})
        })
        .collect();
    let body =
        json!({"result": {"catalog_version": "1", "runner_module": "broca", "models": models}});
    crate::wire::head_model::choices(&serde_json::to_vec(&body).unwrap())
}

#[test]
fn the_form_starts_on_a_plans_model_and_takes_exactly_the_model_named() {
    let mut form = Form::new(
        reef(Placement::Head {
            project: "p".into(),
        }),
        2,
        None,
    );
    // Routing's order puts paid models first: by provider, then model.
    form.finish_models(
        MODEL_RUNNER,
        billed(&[
            ("cloudflare", "@cf/meta/llama-3.1-8b-instruct", "per_token"),
            ("openai", "gpt-5", "subscription"),
            ("openrouter", "qwen/qwen3-coder", "per_token"),
            ("zai", "glm-5", "unknown-later-billing"),
        ]),
    );
    assert_eq!(form.model().unwrap().model, "gpt-5");
    assert_eq!(
        form.models()
            .iter()
            .map(|offered| (offered.model.model.as_str(), offered.paid()))
            .collect::<Vec<_>>(),
        [
            ("@cf/meta/llama-3.1-8b-instruct", true),
            ("gpt-5", false),
            ("qwen/qwen3-coder", true),
            ("glm-5", false),
        ],
        "a model routing doesn't mark as paid isn't called paid"
    );
    let named = Selection::plain;
    assert!(form.pick_selection(&named("openrouter", "qwen/qwen3-coder")));
    assert_eq!(form.model().unwrap().model, "qwen/qwen3-coder");
    assert!(
        !form.pick_selection(&named("openrouter", "gpt-5")),
        "no provider offers that pair"
    );
    assert!(!form.pick_selection(&named("openrouter", "qwen/qwen3-coder")));
    assert_eq!(form.model().unwrap().model, "qwen/qwen3-coder");

    // Every model paid per use: the form still starts on one.
    let mut form = Form::new(form.place, 2, None);
    form.finish_models(
        MODEL_RUNNER,
        billed(&[("cloudflare", "@cf/meta/llama-3.1-8b-instruct", "per_token")]),
    );
    assert!(form.model().is_some());
}

fn with_options(efforts: &[&str], speeds: &[&str]) -> Result<Choices, String> {
    crate::wire::head_model::choices(
        &json!({"result": {
            "catalog_version": "2", "runner_module": "thalamus-harness", "models": [
                {"provider": "anthropic", "model": "claude-opus-5-5",
                 "variants": efforts, "service_tiers": speeds},
                {"provider": "openai", "model": "gpt-5", "service_tiers": ["standard"]}
            ],
        }})
        .to_string()
        .into_bytes(),
    )
}

#[test]
fn a_hire_keeps_the_exact_pick_until_effort_or_speed_is_no_longer_offered() {
    for (efforts, speeds) in [
        (&["low"][..], &["standard", "fast"][..]),
        (&["low", "high"][..], &["standard"][..]),
    ] {
        let mut form = Form::new(
            reef(Placement::Head {
                project: "p".into(),
            }),
            0,
            None,
        );
        form.finish_personas(personas());
        form.finish_models(
            OPENCODE,
            with_options(&["low", "high"], &["standard", "fast"]),
        );
        let chosen = Selection {
            variant: Some("high".into()),
            service_tier: Some("fast".into()),
            ..Selection::plain("anthropic", "claude-opus-5-5")
        };
        assert!(form.pick_selection(&chosen));
        let next = with_options(&["low", "high", "max"], &["standard", "fast"]);
        assert!(form.finish_models(OPENCODE, next));
        assert_eq!(form.model().as_ref(), Some(&chosen));
        assert_eq!(
            form.model_label(&Names::default()).unwrap().name,
            "Claude Opus 5.5 · High · Fast"
        );
        assert!(form.request("Issues", "reef", || "first".into()).is_some());

        assert!(form.finish_models(OPENCODE, with_options(efforts, speeds)));
        assert!(form.model_needs_pick);
        assert_eq!(form.model(), None);
        assert!(
            !form.pick_selection(&chosen),
            "a choice from the old picker is stale"
        );
        assert!(form.request("Issues", "reef", || "second".into()).is_none());
        form.finish_models(
            OPENCODE,
            with_options(&["low", "high"], &["standard", "fast"]),
        );
        assert_eq!(
            form.model(),
            None,
            "a list never puts the retired choice back for the person"
        );
        assert!(form.pick_selection(&chosen));

        assert!(form.pick_harness(1));
        form.finish_models(
            CLAUDE_CODE,
            with_options(&["low", "high"], &["standard", "fast"]),
        );
        assert_eq!(
            form.model(),
            Some(Selection::plain("anthropic", "claude-opus-5-5"))
        );
    }
}

#[test]
fn hire_keeps_the_recorded_key_only_route_and_distinguishes_a_subscription() {
    let names = Names::new();
    for (sample, harness, paid_at, detail, effort) in [
        (
            fixture_bytes!("route-head-choices-v1/api-key-alias-only.json").as_slice(),
            MODEL_RUNNER,
            0,
            "Pay per token",
            Some("high"),
        ),
        (
            fixture_bytes!("route-head-choices-v1/api-key-alias-and-sign-in.json").as_slice(),
            OPENCODE,
            1,
            "OpenAI Platform · Pay per token",
            Some("high"),
        ),
        (
            fixture_bytes!("route-head-choices-platform-v1/opencode2.json").as_slice(),
            OPENCODE,
            4,
            "OpenAI Platform · Pay per token",
            None,
        ),
    ] {
        let pair: Value = serde_json::from_slice(sample).unwrap();
        let choices =
            crate::wire::head_model::choices(&serde_json::to_vec(&pair["reply"]).unwrap()).unwrap();
        let paid = &choices.models[paid_at];
        assert!(paid.pin_only);
        assert_eq!(paid.provider, "openai-platform");
        let model = paid.model.clone();
        let mut form = Form::new(
            reef(Placement::Hire {
                project: "project-reef".into(),
            }),
            0,
            None,
        );
        form.finish_personas(personas());
        if harness == MODEL_RUNNER {
            assert!(form.pick_harness(2));
        }
        assert_eq!(form.harness(), harness);
        form.start_models(harness);
        assert!(form.finish_models(harness, Ok(choices)));
        if paid_at != 0 {
            assert_eq!(form.model().unwrap().provider, "openai");
            assert_eq!(form.model().unwrap().model, model);
            assert_eq!(
                form.model_label(&names).unwrap().detail.as_deref(),
                Some("OpenAI")
            );
            assert!(form.pick_model(paid_at));
        }
        let chosen = form.model_label(&names).unwrap();
        assert_eq!(chosen.detail.as_deref(), Some(detail));
        let expected = Selection {
            variant: effort.map(str::to_owned),
            ..Selection::plain("openai-platform", &model)
        };
        assert_eq!(form.model(), Some(expected.clone()));
        let (_, request, _) = form
            .request("Triage issues.", "head-2", || "k".into())
            .unwrap();
        assert_eq!(request.params()["model"], json!(expected));
    }
}

#[test]
fn the_picked_models_field_tells_a_shared_name_apart_and_keeps_its_billing() {
    let names = Names::new();
    let mut form = Form::new(
        reef(Placement::Hire {
            project: "project-reef".into(),
        }),
        0,
        None,
    );
    form.finish_personas(personas());
    form.finish_models(
        OPENCODE,
        billed(&[
            ("openai-platform", "gpt-6-luna", "per_token"),
            ("openai", "gpt-6-luna", "subscription"),
            ("anthropic-platform", "claude-opus-5-5", "per_token"),
            ("zai", "glm-5", "a-billing-from-later"),
        ]),
    );
    let detail = |words: &str| Some(words.to_owned());
    // Routing's list by provider then model: anthropic-platform, openai,
    // openai-platform, zai.
    assert_eq!(
        form.model_label(&names).unwrap().detail.as_deref(),
        Some("OpenAI")
    );

    // The paid GPT-6 Luna keeps its words on the field and goes out under
    // its own provider.
    assert!(form.pick_model(2));
    assert_eq!(
        form.model_label(&names),
        Some(Label {
            name: "GPT-6 Luna".into(),
            detail: detail("OpenAI Platform \u{b7} Pay per token"),
        })
    );
    let (_, request, _) = form
        .request("Triage issues.", "head-2", || "k".into())
        .unwrap();
    assert_eq!(
        request.params()["model"],
        json!({"provider": "openai-platform", "model": "gpt-6-luna"})
    );

    // A unique paid model says only how it is billed.
    assert!(form.pick_model(0));
    assert_eq!(
        form.model_label(&names).unwrap().detail.as_deref(),
        Some("Pay per token")
    );
    assert_eq!(
        form.request("Triage issues.", "head-2", || "k".into())
            .unwrap()
            .1
            .params()["model"],
        json!({"provider": "anthropic-platform", "model": "claude-opus-5-5"})
    );
}

#[test]
fn a_hire_is_named_after_its_place_with_the_first_number_free() {
    let hire = reef(Placement::Hire {
        project: "p".into(),
    });
    assert_eq!(first_name(&hire, &[]), "head-2");
    assert_eq!(first_name(&hire, &["HEAD-2", "head-3"]), "head-4");
    let cto = reef(Placement::Cto {
        workspace: "w".into(),
        reports_to: None,
    });
    // The person names each workspace head for what it leads.
    assert_eq!(first_name(&cto, &[]), "");
    assert_eq!(first_name(&cto, &["cto"]), "");
    let long = Place {
        name: "a-project-with-a-very-long-name".into(),
        ..reef(Placement::Head {
            project: "p".into(),
        })
    };
    assert_eq!(first_name(&long, &[]).chars().count(), 24);
    let long_head = Place {
        head: Some(Head {
            id: "h".into(),
            name: "a-head-whose-name-is-long".into(),
        }),
        ..reef(Placement::Hire {
            project: "p".into(),
        })
    };
    let named = first_name(&long_head, &[]);
    assert!(
        named.ends_with("-2") && named.chars().count() == 24,
        "{named}"
    );
}

#[test]
fn a_workspace_heads_reports_to_starts_on_you_and_names_the_head_it_is_put_under() {
    let juno = Head {
        id: "agent_00000003".into(),
        name: "Juno".into(),
    };
    let leo = Head {
        id: "agent_00000013".into(),
        name: "Leo".into(),
    };
    let heads = [juno.clone(), leo];
    let mut form = filled(Placement::Cto {
        workspace: "workspace-ocean".into(),
        reports_to: None,
    });
    assert!(form.picks_reports_to());
    assert_eq!(form.place.head, None);
    assert_eq!(
        reports_to_line(form.place.head.as_ref()),
        "A top-level head. Choose another workspace head to put it under one."
    );
    assert_eq!(
        reports_to_rows(&heads, None),
        (vec!["You".into(), "Juno".into(), "Leo".into()], Some(0))
    );

    assert!(form.pick_reports_to(Some(juno.clone())));
    assert!(!form.pick_reports_to(Some(juno.clone())), "nothing changed");
    assert_eq!(
        form.place.placement,
        Placement::Cto {
            workspace: "workspace-ocean".into(),
            reports_to: Some("agent_00000003".into()),
        }
    );
    assert_eq!(
        reports_to_line(form.place.head.as_ref()),
        "Juno briefs it and may hire under it. You can still talk to it directly."
    );
    assert_eq!(reports_to_rows(&heads, form.place.head.as_ref()).1, Some(1));
    assert_eq!(subtitle(&form.place), "On the reef workspace");
    let (_, request, _) = form.request("", "Ada", || "k".into()).unwrap();
    assert_eq!(
        request.params()["placement"]["reports_to"],
        "agent_00000003"
    );

    // Back under the person, the placement names no head.
    assert!(form.pick_reports_to(None));
    let (_, request, _) = form.request("", "Ada", || "k".into()).unwrap();
    assert_eq!(
        request.params()["placement"],
        json!({"role": "workspace_head", "workspace_id": "workspace-ocean"})
    );

    // A head that left the workspace is no longer among the choices.
    let gone = Head {
        id: "agent_gone".into(),
        name: "Gone".into(),
    };
    assert_eq!(reports_to_rows(&heads, Some(&gone)).1, None);

    // Only a workspace head's form has the row.
    let mut hire = filled(Placement::Hire {
        project: "p".into(),
    });
    assert!(!hire.picks_reports_to());
    assert!(!hire.pick_reports_to(Some(juno)));
}

pub(super) fn making(head: Option<&str>) -> Making {
    let sampled = &case("hire-first-note-failed")["request"]["params"];
    let form = filled(Placement::Hire {
        project: "project-reef".into(),
    });
    let (_, request, name) = form
        .request(sampled["purpose"].as_str().unwrap(), "hiree", || {
            "hiree".into()
        })
        .unwrap();
    Making::new(name, request, head.map(str::to_owned))
}

pub(super) fn marks(making: &Making) -> Vec<Mark> {
    making.steps().iter().map(|step| step.mark).collect()
}

#[test]
fn steps_show_only_what_prefrontal_reported() {
    let mut hire = making(Some("head"));
    assert_eq!(marks(&hire), [Mark::Open; 5]);
    assert_eq!(hire.summary().as_deref(), Some("Making hiree…"));
    assert_eq!(
        hire.retry(),
        None,
        "nothing to try again while it is on its way"
    );
    let request = hire.request().clone();
    let failed = Ok(Hired::Failed {
        step: Step::Note,
        code: "note_failed".into(),
        agent: Some("agent_00000004".into()),
        detail: None,
    });
    assert!(hire.finish(&request, failed));
    assert_eq!(
        marks(&hire),
        [Mark::Done, Mark::Done, Mark::Done, Mark::Failed, Mark::Open]
    );
    let steps = hire.steps();
    assert_eq!(
        steps[3].note.as_deref(),
        Some("Its first note didn’t arrive.")
    );
    assert_eq!(steps[2].words, "Start its first chat on OpenCode 2");
    // Try again is the very request that failed, under its key.
    let (operation, again) = hire.retry().unwrap();
    assert_eq!(again, request);
    assert_eq!(operation, request.operation());
    hire.resend();
    assert!(hire.finish(
        &request,
        Ok(Hired::Started {
            agent: "agent_00000004".into()
        })
    ));
    assert_eq!(marks(&hire), [Mark::Done; 5]);
    assert_eq!(hire.started(), Some("agent_00000004"));
    assert!(!hire.can_retry());

    // A head or a CTO tells no head.
    let mut own = making(None);
    assert_eq!(own.steps().len(), 4);
    let request = own.request().clone();
    assert!(own.finish(&request, Err(Failure::Unanswered)));
    assert_eq!(own.state, State::Lost);
    assert_eq!(own.retry().unwrap().1, request);
    assert_eq!(marks(&own), [Mark::Open; 4]);
}

#[test]
fn a_refusal_sends_the_person_back_to_the_form_in_words() {
    let mut hire = making(Some("head"));
    let request = hire.request().clone();
    let reply = serde_json::to_vec(&case("hire-identity-refused")["reply"]).unwrap();
    assert!(hire.finish(&request, crate::wire::hire::hire_reply(Ok(reply))));
    assert_eq!(
        hire.refused().as_deref(),
        Some("Another Fonso in this workspace already has that name.")
    );
    assert!(!hire.can_retry());
}

#[test]
fn a_project_hire_never_blames_the_catalog_workspace_head_rule() {
    let mut hire = making(None);
    let request = hire.request().clone();
    assert!(hire.finish(
        &request,
        Err(Failure::Refused("placement_not_allowed".into()))
    ));
    assert_eq!(
        hire.refused().as_deref(),
        Some("Agent Coordination doesn’t allow this hire in the selected role.")
    );
}

#[test]
fn a_hire_that_another_installation_holds_up_says_so() {
    let mut hire = making(None);
    let request = hire.request().clone();
    assert!(hire.finish(
        &request,
        Err(Failure::Refused("install_review_pending".into()))
    ));
    assert_eq!(
        hire.refused().as_deref(),
        Some("Another installation on this computer hasn’t finished yet. Try again once it has.")
    );
}

#[test]
fn a_hire_into_a_project_without_a_workspace_says_what_to_do() {
    let mut hire = making(None);
    let request = hire.request().clone();
    assert!(hire.finish(
        &request,
        Err(Failure::Refused("unresolved_workspace".into()))
    ));
    assert_eq!(
        hire.refused().as_deref(),
        Some(
            "This project isn\u{2019}t in a workspace yet. Open it under Projects & Workspaces, \
             choose Move to, then hire again."
        )
    );
}

#[test]
fn only_a_refusal_before_any_step_says_nothing_was_created() {
    let mut hire = making(None);
    let request = hire.request().clone();
    let refusal = Hired::Refused {
        code: "future_reason".into(),
        detail: Some("not for display".into()),
    };
    assert!(hire.finish(&request, Ok(refusal.clone())));
    assert_eq!(
        hire.refused().as_deref(),
        Some("The hire was refused. Nothing was created.")
    );
    let mut placed = making(None).with_place(vec!["Create project".into()]);
    placed.placed();
    assert!(placed.finish(&request, Ok(refusal)));
    assert_eq!(placed.refused().as_deref(), Some("The hire was refused."));
    let mut partial = making(None);
    assert!(partial.finish(
        &request,
        Ok(Hired::Failed {
            code: "future_reason".into(),
            step: Step::Chat,
            agent: Some("agent_00000004".into()),
            detail: None,
        })
    ));
    assert!(partial.refused().is_none());
    assert_eq!(
        partial.steps()[2].note.as_deref(),
        Some("The hire couldn’t be made.")
    );
    assert_eq!(
        partial.summary().as_deref(),
        Some("hiree exists, with no chat yet.")
    );
    assert!(partial.can_retry());

    // The list beside the page can show it already while its first step failed.
    for (agent, says) in [
        (
            Some("agent_00000004"),
            "hiree exists, but isn’t set up yet.",
        ),
        (None, "hiree isn’t made yet."),
    ] {
        let mut early = making(None);
        assert!(early.finish(
            &request,
            Ok(Hired::Failed {
                code: "future_reason".into(),
                step: Step::Identity,
                agent: agent.map(str::to_owned),
                detail: None,
            })
        ));
        assert_eq!(early.summary().as_deref(), Some(says));
    }
}

#[test]
fn every_code_the_samples_hold_has_words_of_its_own_and_no_code_shows() {
    let samples: serde_json::Map<String, Value> = serde_json::from_str(SAMPLES).unwrap();
    let fallback = refusal(
        "not-a-code",
        None,
        "hiree",
        OPENCODE,
        "Claude",
        Some("head"),
    );
    let mut codes = 0;
    for (name, sample) in &samples {
        let Some(code) = sample["reply"]["result"]["code"].as_str() else {
            continue;
        };
        let detail = sample["reply"]["result"]["detail"].as_str();
        let words = refusal(code, detail, "hiree", OPENCODE, "Claude Opus", Some("head"));
        assert_ne!(words, fallback, "{name}: {code}");
        assert!(!words.contains('_'), "{name}: {words}");
        codes += 1;
    }
    assert_eq!(codes, 47);
    for name in [
        "hire-nonlocal-start-folder",
        "hire-project-without-local-folders",
    ] {
        let reply = &samples[name]["reply"]["result"];
        let words = refusal(
            reply["code"].as_str().unwrap(),
            reply["detail"].as_str(),
            "hiree",
            OPENCODE,
            "Claude",
            None,
        );
        assert!(
            words.contains("project folder on the computer where it will run"),
            "{name}: {words}"
        );
        assert!(!words.contains("/work/") && !words.contains("project-reef"));
    }
    assert_eq!(
        refusal(
            "workspace_head_hierarchy_unavailable",
            None,
            "hiree",
            OPENCODE,
            "Claude Opus",
            None,
        ),
        "A workspace head can’t report to another workspace head yet."
    );
    for code in ["purpose_required", "purpose_too_long", "agent_not_found"] {
        assert_ne!(
            purpose_refusal(&Failure::Refused(code.into())),
            purpose_refusal(&Failure::Refused("other".into())),
            "{code}"
        );
    }
}

#[test]
fn a_hires_purpose_can_change_but_not_be_cleared() {
    let (_, request) = purpose_change("agent_00000004", " Issues ", true).unwrap();
    assert_eq!(request.params()["purpose"], " Issues ");
    assert!(purpose_change("agent_00000004", "  ", true).is_err());
    let (_, cleared) = purpose_change("agent_00000003", "", false).unwrap();
    assert_eq!(
        cleared.params(),
        &case("clear-purpose")["request"]["params"]
    );
    assert_eq!(
        purpose_change("a", &"x".repeat(501), false).unwrap_err(),
        PURPOSE_TOO_LONG
    );
}

fn listed(at: usize) -> Decision {
    let list = serde_json::to_vec(&case("ask-list-open-proposals")["reply"]).unwrap();
    let (rows, _) = crate::wire::asks::pending(&list).unwrap();
    rows[at].ask.hire.clone().unwrap()
}

#[test]
fn a_hire_proposal_offers_hire_change_first_and_decline_and_a_retire_only_hold_or_decline() {
    let hire = listed(0);
    assert_eq!(
        proposal::offers(&hire),
        [Offer::Decline, Offer::ChangeFirst, Offer::Hire]
    );
    assert_eq!(proposal::title("Mae", &hire), "Mae proposes hiring a Fonso");
    let retire = listed(1);
    assert_eq!(
        proposal::offers(&retire),
        [Offer::Decline, Offer::HoldToRetire]
    );
    assert_eq!(
        proposal::title("Mae", &retire),
        "Mae proposes retiring hiree"
    );
    let Decision::Hire(proposed) = &hire else {
        unreachable!()
    };
    let persona = proposal::persona_words(&proposed.persona, Default::default(), "Mae", true);
    assert_eq!(persona, ("persona-swe-head from @cortexkit".into(), None));
    let rows = proposal::hire_rows(
        proposed,
        Some("reef"),
        Some("Mae"),
        persona.clone(),
        None,
        &Default::default(),
        false,
    );
    let labels: Vec<_> = rows.iter().map(|row| row.label).collect();
    assert_eq!(
        labels,
        ["Name", "In", STARTS_IN, IN_CHARGE_OF, PERSONA, RUNS_ON]
    );
    assert_eq!(rows[1].sub.as_deref(), Some("Reports to Mae"));
    // The folder the proposal froze, under In, as it names it.
    assert_eq!(rows[2].value, "/work/hire-app/project");
    assert_eq!(rows[2].sub, None);
    assert_eq!(rows[5].value, "OpenCode 2");
    // A proposal that froze no folder claims none, unless its project was
    // made with no folder, which starts in a private one.
    let unfrozen = Proposed {
        start_folder: None,
        ..proposed.clone()
    };
    let labels = |private: bool| -> Vec<(&str, String)> {
        proposal::hire_rows(
            &unfrozen,
            Some("reef"),
            Some("Mae"),
            persona.clone(),
            None,
            &Default::default(),
            private,
        )
        .into_iter()
        .map(|row| (row.label, row.value))
        .filter(|(label, _)| *label == STARTS_IN)
        .collect()
    };
    assert!(labels(false).is_empty());
    assert_eq!(labels(true), [(STARTS_IN, "A private folder".to_owned())]);
    // A workspace head's proposal has no folder to start in.
    let cto = Proposed {
        placement: Some(Placement::Cto {
            workspace: "workspace-ocean".into(),
            reports_to: None,
        }),
        ..proposed.clone()
    };
    let rows = proposal::hire_rows(&cto, None, None, persona, None, &Default::default(), false);
    assert!(rows.iter().all(|row| row.label != STARTS_IN));
}

#[test]
fn an_approved_proposal_reads_how_it_ended_and_a_lost_answer_goes_again_unchanged() {
    let hire = listed(0);
    let mut card = Card::default();
    let (_, request) = card
        .request("ask-hire-started", Answer::Approve, None, 7)
        .unwrap();
    card.start(Answer::Approve, request.clone());
    assert!(
        card.request("ask-hire-started", Answer::Approve, None, 8)
            .is_none()
    );
    assert_eq!(
        card.line(&hire, "Mae"),
        Some(("Hiring proposed-alfonso…".into(), false))
    );
    let lost = Refused {
        maybe_sent: true,
        ..Refused::new("no answer")
    };
    assert!(card.finish(&request, Err(lost)));
    assert_eq!(card.retry().unwrap().1, request);
    card.start(Answer::Approve, request.clone());
    assert!(card.finish(&request, Ok(())));
    assert!(card.outcome_due());
    card.start_outcome();
    assert!(card.finish_outcome(Ok(Some(Outcome {
        resolution: None,
        made: None
    }))));
    assert!(card.read_again(), "still being carried out");
    card.start_outcome();
    card.finish_outcome(Ok(Some(Outcome {
        resolution: Some("started".into()),
        made: Some("agent_00000011".into()),
    })));
    assert!(!card.read_again());
    assert_eq!(card.made(), Some("agent_00000011"));
    assert_eq!(
        card.line(&hire, "Mae"),
        Some(("proposed-alfonso is hired.".into(), false))
    );
    let partial = proposal::outcome_words("runner_unsupported", &hire, "Mae");
    assert!(
        partial.1 && partial.0.starts_with("The hire stopped: OpenCode 2"),
        "{partial:?}"
    );

    let retire = listed(1);
    let mut card = Card::default();
    let (_, request) = card
        .request("ask-retire", Answer::Decline, None, 7)
        .unwrap();
    assert_eq!(request.params()["answer"], "Decline");
    card.start(Answer::Decline, request.clone());
    assert!(card.finish(&request, Ok(())));
    assert!(!card.outcome_due(), "a decline has nothing to follow");
    assert!(matches!(
        card.stage,
        Stage::Taken(Answer::Decline, Followed::Read(None))
    ));
    assert!(
        card.line(&retire, "Mae")
            .unwrap()
            .0
            .starts_with("You declined.")
    );
    assert!(proposal::outcome_words("retire_target_merged", &retire, "Mae").1);
    let (words, failed) = proposal::outcome_words("has_reports", &retire, "Mae");
    assert!(failed);
    assert!(
        words.ends_with("still has heads reporting to it. Move or retire them first."),
        "a head with reports says why it wasn't retired: {words}"
    );
    assert_eq!(
        super::refusal("name_conflict", None, "Juniper", "opencode", "m", None),
        "Another Fonso in this workspace already has that name."
    );
}

/// The decline the samples record, built by the card from what the person
/// typed: the reply goes as typed, a blank one not at all, and one longer
/// than Prefrontal takes sends nothing.
#[test]
fn a_decline_carries_the_reply_as_typed_and_a_reply_too_long_sends_nothing() {
    let card = Card::default();
    let sampled = case("ask-decline-with-reply")["request"]["params"].clone();
    let ask = sampled["requestID"].as_str().unwrap();
    let typed = sampled["reply"].as_str().unwrap();
    let at = sampled["answeredAt"].as_i64().unwrap();
    let (_, request) = card.request(ask, Answer::Decline, Some(typed), at).unwrap();
    assert_eq!(request.params(), &sampled);

    let bare = case("ask-decline-without-reply")["request"]["params"].clone();
    let ask = bare["requestID"].as_str().unwrap();
    for empty in [None, Some(""), Some("  \n ")] {
        let (_, request) = card.request(ask, Answer::Decline, empty, at).unwrap();
        assert_eq!(request.params(), &bare, "{empty:?}");
    }

    // Prefrontal counts characters once trimmed, so spaces around a reply
    // of exactly the most it takes still fit.
    let most = "é".repeat(crate::wire::hire::REPLY_MAX);
    assert!(proposal::reply_fits(&format!("  {most}\n")));
    assert!(
        card.request(ask, Answer::Decline, Some(&format!("  {most}\n")), at)
            .is_some()
    );
    let over = format!("{most}!");
    assert!(!proposal::reply_fits(&over));
    assert!(
        card.request(ask, Answer::Decline, Some(&over), at)
            .is_none()
    );
    assert_eq!(proposal::reply_label("Mae"), "Tell Mae why (optional)");
}

/// A reply never joins an approval, whatever the field holds: the request
/// Prefrontal refuses in the samples can't be built.
#[test]
fn an_approval_never_carries_a_reply() {
    let card = Card::default();
    let refused = case("ask-approve-with-reply-refused")["request"]["params"].clone();
    let ask = refused["requestID"].as_str().unwrap();
    let reply = refused["reply"].as_str().unwrap();
    let at = refused["answeredAt"].as_i64().unwrap();
    let (_, request) = card.request(ask, Answer::Approve, Some(reply), at).unwrap();
    assert_ne!(request.params(), &refused);
    assert_eq!(
        request.params(),
        &json!({"answer": "Approve", "answeredAt": at, "requestID": ask})
    );
}

/// A refusal of the retry says nothing about whether the original decline
/// arrived. Only a refusal of the first attempt can reopen the card.
#[test]
fn a_lost_decline_goes_again_unchanged_and_a_refused_one_reads_in_words() {
    let sampled = case("ask-decline-with-reply")["request"]["params"].clone();
    let ask = sampled["requestID"].as_str().unwrap();
    let typed = sampled["reply"].as_str().unwrap();
    let mut card = Card::default();
    let (_, request) = card.request(ask, Answer::Decline, Some(typed), 1).unwrap();
    card.start(Answer::Decline, request.clone());
    let lost = Refused {
        maybe_sent: true,
        ..Refused::new("no answer")
    };
    assert!(card.finish(&request, Err(lost)));
    assert!(!card.open(), "only Try again sends a lost answer");
    assert_eq!(card.retry().unwrap().1, request);

    card.start(Answer::Decline, request.clone());
    let refusal = || {
        crate::wire::hire::answer_reply(Err(subc_client_rs::CallError::Module(
            serde_json::from_value(case("ask-approve-with-reply-refused")["reply"].clone())
                .unwrap(),
        )))
    };
    assert!(card.finish(&request, refusal()));
    assert!(!card.open());
    assert_eq!(card.retry().unwrap().1, request);

    let mut card = Card::default();
    card.start(Answer::Decline, request.clone());
    assert!(card.finish(&request, refusal()));
    assert!(card.open());
    assert_eq!(card.retry(), None);
    let (words, failed) = card.line(&listed(0), "Mae").unwrap();
    assert!(failed);
    assert_eq!(
        words,
        "Your reply wasn\u{2019}t taken, so nothing was declined. A reply is plain text of up to \
         2,000 characters."
    );
}

/// A project made with no folder hires into a private folder Prefrontal
/// makes, which its Starts in row names in words, never by a path. A
/// workspace head's form keeps the Works in row, naming the workspace's
/// folder, or a dash where the registry doesn't say.
#[test]
fn a_project_with_no_folder_starts_in_a_private_folder_and_a_workspace_head_works_in_its_own() {
    let place = Place::project("pj-personal", "Personal", None, Folders::Private);
    assert_eq!(
        Form::new(place, 0, None).starts_in(),
        Some(StartsIn::Private)
    );
    let cto = Place::cto("ck", "Bakehouse", Some("/work".into()));
    assert_eq!(folder_words(&cto), "/work");
    assert_eq!(
        WORKS_IN_NOTE,
        "The workspace’s folder. It reads every Fonso’s board, asks and work here, and starts \
         no workers."
    );
    assert_eq!(Form::new(cto, 0, None).starts_in(), None);
    assert_eq!(
        folder_words(&Place::cto("ck", "Bakehouse", None)),
        "\u{2014}"
    );
}

/// An answer the app never sent leaves the card open with why, so the
/// person can press again. After an answer that may have arrived, it proves
/// nothing about that one: only Try again is offered, for the same answer.
#[test]
fn an_unsent_answer_opens_the_card_again_unless_an_earlier_one_may_have_arrived() {
    let unsent = || Refused::new("Agent Coordination can\u{2019}t be reached right now.");
    let mut card = Card::default();
    let (_, request) = card.request("ask-hire", Answer::Approve, None, 7).unwrap();
    card.start(Answer::Approve, request.clone());
    assert!(card.finish(&request, Err(unsent())));
    assert!(card.open() && !card.uncertain());
    assert_eq!(card.retry(), None);
    assert_eq!(card.line(&listed(0), "Mae"), Some((unsent().reason, true)));

    let (_, request) = card.request("ask-hire", Answer::Approve, None, 8).unwrap();
    card.start(Answer::Approve, request.clone());
    let lost = Refused {
        maybe_sent: true,
        ..Refused::new("no answer")
    };
    assert!(card.finish(&request, Err(lost)));
    card.start(Answer::Approve, request.clone());
    assert!(card.finish(&request, Err(unsent())));
    assert!(!card.open() && card.uncertain());
    assert_eq!(card.retry().unwrap().1, request);
}

/// Two codes have several causes. Agent Coordination's sentence says which one
/// it is and what helps; a version that gives none leaves the app's own.
#[test]
fn a_code_with_several_causes_takes_the_sentence_that_came_with_it() {
    let says = |code, detail| reason(code, detail, "Mae", "broca", "Sonnet", None, None, FAILED);
    let taken = "The project already has a Fonso, mae, whose hire didn't finish. Try that hire again, or retire mae first.";
    assert_eq!(says("placement_taken", Some(taken)), taken);
    assert_eq!(says("start_failed", Some(taken)), taken);
    for none in [None, Some(""), Some("plan_unserved")] {
        assert_eq!(
            says("placement_taken", none),
            "That place already has a Fonso in it."
        );
        assert_eq!(says("start_failed", none), "Its first chat didn’t start.");
    }
}

/// A form on `placement` with the choices `kept` of private personas listed.
fn with_private(placement: Placement, kept: &[(&str, char, bool)]) -> Form {
    let mut form = filled(placement);
    form.finish_personas(Ok(private::choices(kept)));
    form
}

fn sent_persona(form: &Form) -> Option<Value> {
    let (operation, request, _) = form.request("Issues", "notes", || "key".into())?;
    assert_eq!(operation.choice.as_bytes(), request.body());
    Some(request.params()["persona"].clone())
}

#[test]
fn a_saved_persona_is_preselected_for_hire_only_once_offered() {
    let record = private::sample();
    let reply = &record["reply"];
    let selector = &reply["result"]["choices"][2]["selector"];
    let slot = crate::wire::persona_authoring::SlotReference::parse(&format!(
        "{}@{}",
        selector["package"].as_str().unwrap(),
        selector["version"].as_str().unwrap()
    ))
    .unwrap();
    let mut form = filled(Placement::Hire {
        project: "reef".into(),
    });
    form.ask_for_private_persona(&slot);
    assert_eq!(sent_persona(&form), None);
    form.finish_personas(crate::wire::agent_details::persona_choices_reply(Ok(
        serde_json::to_vec(reply).unwrap(),
    )));
    assert_eq!(sent_persona(&form).as_ref(), Some(selector));
}

/// A private persona can be hired with wherever the form hires, by the
/// selector the list gave, and nothing is asked or waited for first.
#[test]
fn a_private_persona_is_offered_and_hired_with_by_its_version() {
    let record = private::sample();
    let selector = &record["reply"]["result"]["choices"][2]["selector"];
    for placement in [
        Placement::Hire {
            project: "reef".into(),
        },
        Placement::Head {
            project: "reef".into(),
        },
        Placement::Cto {
            workspace: "ocean".into(),
            reports_to: None,
        },
    ] {
        let mut form = filled(placement);
        form.finish_personas(crate::wire::agent_details::persona_choices_reply(Ok(
            serde_json::to_vec(&record["reply"]).unwrap(),
        )));
        // The default stays picked; the private persona is one of the rows.
        assert_eq!(
            sent_persona(&form),
            Some(json!({"package": "@cortexkit/persona-swe-head"}))
        );
        assert_eq!(form.persona_rows().len(), 3);
        assert!(form.pick_persona(PersonaAt::Choice(2)));
        assert_eq!(form.blocked("Issues", "notes"), None);
        assert_eq!(sent_persona(&form).as_ref(), Some(selector));
        // What it is made of is read by that same version.
        let slot = format!(
            "{}@{}",
            selector["package"].as_str().unwrap(),
            selector["version"].as_str().unwrap()
        );
        assert_eq!(form.preview_due(), Some(slot.clone()));
        assert_eq!(form.picked_version(), Some(slot));
    }
    // One the service calls not ready, or whose version it doesn't name, is
    // shown with why and can't be picked.
    type Change = fn(&mut Value);
    let changes: [(Change, &str); 2] = [
        (
            |choice| choice["selectable"] = json!(false),
            private_personas::NEEDS_MORE,
        ),
        (
            |choice| drop(choice.as_object_mut().unwrap().remove("selector")),
            private_personas::UNNAMED,
        ),
    ];
    for (change, why) in changes {
        let mut record = record.clone();
        // Before a hire no Fonso runs any of them.
        record["reply"]["result"]["choices"][2]["current"] = json!(false);
        change(&mut record["reply"]["result"]["choices"][2]);
        let mut form = filled(Placement::Head {
            project: "reef".into(),
        });
        form.finish_personas(crate::wire::agent_details::persona_choices_reply(Ok(
            serde_json::to_vec(&record["reply"]).unwrap(),
        )));
        assert_eq!(form.persona_rows().len(), 2);
        assert_eq!(form.private_waiting(), [("notes", why.into())]);
        assert!(!form.pick_persona(PersonaAt::Choice(2)));
    }
}

/// The person saves a new version while the form is open: the pick moves to
/// it once the list has it, and until then nothing can be hired.
#[test]
fn a_new_version_of_the_picked_persona_takes_its_place() {
    let head = || Placement::Head {
        project: "reef".into(),
    };
    let notes = private::NOTES;
    let version = |mark| Some(json!({"package": notes, "version": private::digest(mark)}));
    let mut form = with_private(head(), &[(notes, 'a', false)]);
    assert!(form.set_versions(private::known(&[(notes, 'a', "My notes", true)])));
    assert!(form.pick_persona(PersonaAt::Choice(2)));
    assert_eq!(form.persona_title(form.persona().unwrap()), "My notes");
    assert_eq!(sent_persona(&form), version('a'));

    let saved = private::known(&[
        (notes, 'a', "My notes", false),
        (notes, 'b', "Notes 2", true),
    ]);
    assert!(form.set_versions(saved.clone()));
    assert!(!form.set_versions(saved));
    assert_eq!(
        form.blocked("Issues", "notes"),
        Some(private_personas::READING_VERSIONS)
    );
    assert_eq!(sent_persona(&form), None);
    assert!(form.rereads_personas());
    form.start_personas();
    assert!(!form.rereads_personas());
    // A read that fails leaves what was read, still without the new version.
    form.finish_personas(Err(Failure::Unanswered));
    assert_eq!(form.persona_rows().len(), 2);
    assert_eq!(
        form.private_waiting(),
        [("Notes 2", private_personas::CANT_TELL.into())]
    );
    // Opening the list asks once more.
    form.list_opened();
    assert!(form.rereads_personas());
    form.start_personas();
    form.finish_personas(Ok(private::choices(&[
        (notes, 'a', false),
        (notes, 'b', false),
    ])));
    assert_eq!(form.persona_title(form.persona().unwrap()), "Notes 2");
    assert_eq!(sent_persona(&form), version('b'));
    assert!(form.private_waiting().is_empty());

    // Once it is gone nothing stands in for it.
    form.persona_refused(Some(private_personas::MISSING));
    assert!(form.rereads_personas());
    form.start_personas();
    form.finish_personas(Ok(private::choices(&[])));
    assert!(form.persona().is_none());
    assert_eq!(
        form.blocked("Issues", "notes"),
        Some("This persona isn\u{2019}t on this computer any more. Pick another.")
    );
    assert!(form.pick_persona(PersonaAt::Choice(1)));
    assert_eq!(form.blocked("Issues", "notes"), None);
}

/// A paired computer lists every version of its private personas, and only it
/// knows the newest: one with several shows why it can't be picked, and one
/// with a single version can be.
#[test]
fn a_paired_forms_private_persona_with_several_versions_is_shown_with_why() {
    let mut form = with_private(
        Placement::Hire {
            project: "reef".into(),
        },
        &[],
    );
    form.go_there(Some("Workshop"), 0, None);
    let (notes, desk) = (private::NOTES, "local:persona-desk");
    form.finish_personas(Ok(private::choices(&[
        (desk, 'd', false),
        (notes, 'a', false),
        (notes, 'b', false),
    ])));
    form.set_versions(Versions::There(Some("Workshop".into())));
    let offered: Vec<_> = form
        .persona_rows()
        .into_iter()
        .map(|(at, choice, _)| (at, choice.persona.id.clone()))
        .collect();
    assert_eq!(offered[2..], [(2, desk.to_owned())]);
    assert_eq!(
        form.private_waiting(),
        [(
            "notes",
            "Alfonso can\u{2019}t tell which of its versions is the newest. Pick it on Workshop."
                .into()
        )]
    );
    assert!(!form.pick_persona(PersonaAt::Choice(3)));
}

/// Agent Coordination's recorded refusals of a private persona, in words.
#[test]
fn the_refusals_of_a_private_persona_say_what_to_do() {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/hire-persona-v1.10/samples.json"
    ))
    .unwrap();
    for (name, words) in [
        (
            "private-name-missing",
            "This persona isn\u{2019}t on this computer any more. Pick another.",
        ),
        (
            "private-digest-wrong-name",
            "This persona isn\u{2019}t on this computer any more. Pick another.",
        ),
        (
            "private-name-ambiguous",
            "More than one persona on this computer has that name. Pick one again.",
        ),
        (
            "private-name-changed",
            "This persona changed in the meantime. Pick it again, then hire.",
        ),
    ] {
        let served = &samples[name]["reply"]["result"];
        assert_eq!(
            refusal(
                served["code"].as_str().unwrap(),
                served["detail"].as_str(),
                "notes",
                OPENCODE,
                "",
                None
            ),
            words,
            "{name}"
        );
    }
    // Agent Coordination names this refusal, but recorded no hire with it.
    assert_eq!(
        refusal(
            "persona_dependency_missing",
            None,
            "notes",
            OPENCODE,
            "",
            None
        ),
        "Something this persona needs isn\u{2019}t installed on this computer. Install it, then hire."
    );
}
