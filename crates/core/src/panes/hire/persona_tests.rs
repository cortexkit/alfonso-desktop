//! The hire card's and the hire form's persona beyond Prefrontal's choices,
//! from Prefrontal's `hire-persona-v1` samples: a Catalog persona's lists
//! and the picks Approve sends, a persona the head wrote and the changes it
//! proposes, what Change first copies, and the form's Made of row.

use crate::wire::harness_switch::OPENCODE;
use serde_json::{Value, json};

use super::picks::{self, Picked};
use super::proposal::{self, Card, Known};
use super::*;
use crate::wire::agent_configuration::{self as configuration, NOT_INSTALLED};
use crate::wire::hire::{Answer, Decision, Persona, Proposed, Section};

const PERSONA_SAMPLES: &str =
    include_str!("../../../../../fixtures/hire-persona-v1.10/samples.json");
const CHOICE_SAMPLE: &str =
    include_str!("../../../../../fixtures/agent-persona-v1/choices-without-agent.json");
const CONFIGURATION: &str =
    include_str!("../../../../../fixtures/agent-configuration-v1.5/samples.json");

fn case(samples: &str, name: &str) -> Value {
    let samples: Value = serde_json::from_str(samples).unwrap();
    samples[name].clone()
}

/// The proposal a sampled list of open asks carries.
fn proposed(name: &str) -> Proposed {
    let body = serde_json::to_vec(&case(PERSONA_SAMPLES, name)["reply"]).unwrap();
    let (rows, _) = crate::wire::asks::pending(&body).unwrap();
    match rows[0].ask.hire.clone() {
        Some(Decision::Hire(proposed)) => proposed,
        other => panic!("{name}: {other:?}"),
    }
}

fn sections() -> Vec<Section> {
    proposed("catalog-card-with-picks").picks
}

/// A form changing `proposed`, with Prefrontal's choices and the models
/// read, and `picked` as the card held it.
fn changing(proposed: &Proposed, picked: Vec<(String, Vec<String>)>) -> Form {
    let place = Place {
        placement: proposed.placement.clone().unwrap(),
        name: "reef".into(),
        head: Some(Head {
            id: "agent_00000002".into(),
            name: "head".into(),
        }),
        folder: None,
        // The folder every sampled proposal freezes.
        folders: Folders::one("/work/hire-persona/project"),
    };
    let mut form = Form::changing(place, "ask", proposed, picked).expect("a changeable proposal");
    let record: Value = serde_json::from_str(CHOICE_SAMPLE).unwrap();
    let reply = serde_json::to_vec(&record["reply"]);
    form.finish_personas(crate::wire::agent_details::persona_choices_reply(Ok(
        reply.unwrap()
    )));
    form.start_models(OPENCODE);
    let body = json!({"result": {"catalog_version": "1", "runner_module": "thalamus-harness",
        "models": [{"provider": "anthropic", "model": "claude-opus-4-7", "service_tiers": ["standard"]}]}});
    let models = crate::wire::head_model::choices(&serde_json::to_vec(&body).unwrap());
    form.finish_models(OPENCODE, models);
    form
}

#[test]
fn a_local_proposal_keeps_only_the_exact_installed_package_and_its_tool_choices() {
    let mut proposal = proposed("desktop-pending-compose");
    let id = "@example/persona-triage";
    proposal.persona = Persona::Builtin(id.into());
    proposal.persona_digest = None;
    let mut form = changing(&proposal, Vec::new());
    let other = json!({"id":"swe-head", "title":"Default", "description":"", "selectable":true,"default":true,"source":{"kind":"builtin"}});
    let same = json!({"id":id,"title":"Installed", "description":"", "selectable":true,"source":{"kind":"catalog","package":id,"version":"1.0.0"}});
    let choices = |list: Value| {
        crate::wire::agent_details::persona_choices_reply(Ok(serde_json::to_vec(
            &json!({"result":{"choices":list}}),
        )
        .unwrap()))
    };
    form.finish_personas(choices(json!([other, same])));
    assert_eq!(form.persona_at(), Some(PersonaAt::Choice(1)));
    let (_, hire, _) = form
        .request(PURPOSE, "changed-name", || "key".into())
        .unwrap();
    assert_eq!(hire.params()["persona"], id);
    assert!(hire.params().get("installed_persona_version").is_none());
    assert_eq!(
        hire.params()["configuration"],
        json!([{"checked":false,"id":"code.read/v1","kind":"capability"}])
    );
    for rows in [json!([other]), json!([other, same, same])] {
        form.finish_personas(choices(rows));
        assert_eq!(form.persona_at(), None);
        assert!(
            form.request(PURPOSE, "changed-name", || panic!("chose a replacement"))
                .is_none()
        );
        assert!(form.pick_persona(PersonaAt::Choice(0)));
        let (_, hire, _) = form
            .request(PURPOSE, "changed-name", || "key".into())
            .unwrap();
        assert_eq!(hire.params()["persona"], "swe-head");
        assert!(hire.params().get("configuration").is_none());
    }
}

#[test]
fn a_proposals_persona_wins_over_the_default() {
    let mut builtin = proposed("desktop-pending-compose");
    builtin.persona = Persona::Builtin("explicit-head".into());
    let mut form = changing(&builtin, Vec::new());
    let read = json!({"result": {"choices": [
        {"id":"swe-head", "title":"SWE head", "description":"", "selectable":true, "default":true, "source":{"kind":"builtin"}},
        {"id":"explicit-head", "title":"Explicit head", "description":"", "selectable":true, "source":{"kind":"builtin"}}
    ]}});
    form.finish_personas(crate::wire::agent_details::persona_choices_reply(Ok(read
        .to_string()
        .into_bytes())));
    assert_eq!(form.persona().unwrap().persona.id, "explicit-head");

    for name in ["catalog-card-with-picks", "desktop-pending-compose"] {
        let form = changing(&proposed(name), Vec::new());
        assert_eq!(form.persona_at(), Some(PersonaAt::Proposal), "{name}");
    }
}

const PURPOSE: &str = "Triage new GitHub issues for this project.";

fn picked(sections: &[Section], presses: &[(&str, &str)]) -> Picked {
    let mut picked = Picked::default();
    for (key, id) in presses {
        let section = sections.iter().find(|one| one.key == *key).unwrap();
        assert!(picked.toggle(section, id), "{key} {id}");
    }
    picked
}

#[test]
fn a_hire_card_list_takes_its_count_of_picks_as_checks_or_radio_buttons() {
    let sections = sections();
    let (calendars, digest) = (&sections[0], &sections[1]);
    assert!(!picks::single(calendars) && picks::single(digest));
    assert_eq!(picks::choose(calendars), "Choose 1 to 3");
    assert_eq!(picks::choose(digest), "Choose 1");
    let mut list = calendars.clone();
    list.min = 0;
    list.max = 2;
    assert_eq!(picks::choose(&list), "Choose up to 2");
    list.min = 2;
    assert_eq!(picks::choose(&list), "Choose 2");

    let mut picked = Picked::default();
    assert!(!picked.complete(&sections), "nothing starts picked");
    // A radio button takes the pick from the others.
    assert!(picked.toggle(digest, "room-planning"));
    assert!(picked.toggle(digest, "room-updates"));
    assert!(!picked.toggle(digest, "room-updates"));
    assert!(!picked.is_on(digest, "room-planning"));
    // A check turns on while the list takes more, and off again.
    for id in ["also-bound", "cal-personal", "cal-shared"] {
        assert!(picked.toggle(calendars, id));
    }
    assert!(!picked.takes_more(calendars));
    assert!(picked.toggle(calendars, "cal-shared"));
    assert!(picked.takes_more(calendars));
    assert!(!picked.toggle(calendars, "not-on-the-card"));
    let mut list = calendars.clone();
    list.max = 2;
    assert!(
        !picked.toggle(&list, "cal-shared"),
        "a full list takes no more"
    );
    assert!(picked.complete(&sections));
    assert_eq!(
        picked.shown(&sections),
        [
            (
                "Calendars this pack may read",
                vec!["Work calendar", "Personal (iCloud)"]
            ),
            ("Room for the daily digest", vec!["Updates"]),
        ]
    );
}

/// Hire on a Catalog persona's card waits until each list has its picks,
/// then sends exactly the picks shown, in the order picked, as the sample
/// records; once it is on its way, the picks no longer change.
#[test]
fn hire_on_a_catalog_card_sends_exactly_the_picks_as_sampled() {
    let sections = sections();
    let sample = case(PERSONA_SAMPLES, "catalog-approve-with-picks");
    let params = &sample["request"]["params"];
    let (ask, at) = (
        params["requestID"].as_str().unwrap(),
        params["answeredAt"].as_i64().unwrap(),
    );
    let mut card = Card::default();
    assert_eq!(card.approve(ask, &sections, at), None, "nothing is picked");
    assert!(card.pick(&sections[0], "cal-personal"));
    assert!(card.pick(&sections[0], "also-bound"));
    assert_eq!(card.approve(ask, &sections, at), None, "a list waits");
    assert!(card.pick(&sections[1], "room-updates"));
    let (operation, request) = card.approve(ask, &sections, at).unwrap();
    assert_eq!(request.params(), params);
    assert_eq!(operation.target, ask);
    card.start(Answer::Approve, request.clone());
    assert!(!card.pick(&sections[1], "room-planning"));
    assert_eq!(card.approve(ask, &sections, at), None);
    // A persona that offers no lists approves as any hire does.
    let plain = Card::default();
    let (_, request) = plain.approve(ask, &[], at).unwrap();
    assert!(request.params().get("selections").is_none());
}

#[test]
fn the_persona_row_names_a_catalog_persona_by_the_catalogs_words() {
    let catalog = proposed("catalog-card-with-picks").persona;
    let known = Known {
        title: None,
        publisher: Some("CortexKit"),
    };
    assert_eq!(
        proposal::persona_words(&catalog, known, "Mae", true),
        (
            "hire-persona 1.0.0 from CortexKit".into(),
            Some(proposal::FROM_CATALOG.into())
        )
    );
    // Without the Catalog's list, its scope names the publisher.
    let (value, _) = proposal::persona_words(&catalog, Known::default(), "Mae", true);
    assert_eq!(value, "hire-persona 1.0.0 from @cortexkit");
}

#[test]
fn the_persona_row_says_who_wrote_a_persona_and_what_it_is_built_on() {
    let written = proposed("desktop-pending-compose").persona;
    let known = Known {
        title: Some(("Alfonso", Some("Built in"))),
        publisher: None,
    };
    assert_eq!(
        proposal::persona_words(&written, known, "Mae", true),
        (
            "New: Issue Triage".into(),
            Some(
                "Triage recurring reports. Built on Alfonso, written by Mae. It is saved in this \
                 workspace when you approve."
                    .into()
            )
        )
    );
    let (_, line) = proposal::persona_words(&written, Known::default(), "Mae", false);
    assert_eq!(
        line.as_deref(),
        Some("Triage recurring reports. Built on swe-head, written by Mae.")
    );
}

/// The Changes row names each change by the item's title where the app
/// holds one, by its id where nothing does, and is left out when the head
/// changed nothing.
#[test]
fn the_changes_row_names_what_the_head_changed() {
    let changes = proposed("desktop-pending-compose").configuration;
    let titled = proposal::changes_row(
        &changes,
        |kind, id| (kind == "capability" && id == "code.read/v1").then(|| "Code reading".into()),
        "Mae",
    )
    .unwrap();
    assert_eq!(titled.label, proposal::CHANGES);
    assert_eq!(titled.value, "Code reading off");
    assert_eq!(
        titled.sub.as_deref(),
        Some("What Mae changed from the persona\u{2019}s own choices.")
    );
    let bare = proposal::changes_row(&changes, |_, _| None, "Mae").unwrap();
    assert_eq!(bare.value, "code.read/v1 off");
    assert_eq!(proposal::changes_row(&[], |_, _| None, "Mae"), None);
}

/// Change first on a Catalog persona's proposal keeps the persona and the
/// card's picks to show, holds Hire back in words, and lets a built-in
/// persona be picked instead, which hires with none of the proposal's.
#[test]
fn a_changed_catalog_hire_waits_until_another_persona_is_picked() {
    let catalog = proposed("catalog-card-with-picks");
    let sections = sections();
    let shown = picked(
        &sections,
        &[("calendar", "cal-personal"), ("digest", "room-updates")],
    );
    let lists: Vec<(String, Vec<String>)> = shown
        .shown(&sections)
        .into_iter()
        .map(|(list, labels)| {
            let labels = labels.into_iter().map(str::to_owned).collect();
            (list.to_owned(), labels)
        })
        .collect();
    let mut form = changing(&catalog, lists.clone());
    assert_eq!(form.persona_at(), Some(PersonaAt::Proposal));
    assert!(form.catalog_picked());
    assert_eq!(form.picked_lists(), lists.as_slice());
    assert_eq!(
        form.blocked(PURPOSE, "catalog-hire"),
        Some(PROPOSED_CATALOG)
    );
    assert!(
        form.request(PURPOSE, "catalog-hire", || "key".into())
            .is_none()
    );
    assert_eq!(form.persona_order()[0], PersonaAt::Proposal);
    // A built-in persona lets it hire, with nothing of the proposal's.
    let builtin = form
        .persona_rows()
        .iter()
        .find(|(_, choice, _)| choice.persona.id == "swe-head")
        .map(|(at, ..)| *at)
        .unwrap();
    assert!(form.pick_persona(PersonaAt::Choice(builtin)));
    assert!(form.picked_lists().is_empty());
    let (_, request, _) = form
        .request(PURPOSE, "catalog-hire", || "key".into())
        .expect("a built-in persona hires");
    assert_eq!(request.params()["persona"], "swe-head");
    assert_eq!(request.params()["proposal"], "ask");
    assert!(request.params().get("configuration").is_none());
    // And the Catalog persona can be picked again.
    assert!(form.pick_persona(PersonaAt::Proposal));
    assert_eq!(
        form.blocked(PURPOSE, "catalog-hire"),
        Some(PROPOSED_CATALOG)
    );
}

#[test]
fn a_listed_catalog_persona_hires_with_exactly_the_sampled_package() {
    let sample = case(PERSONA_SAMPLES, "catalog-app-already");
    let params = &sample["request"]["params"];
    let text = |field: &str| params[field].as_str().unwrap();
    let package = params["persona"]["package"].as_str().unwrap();
    let place = Place {
        placement: Placement::read(&params["placement"]).unwrap(),
        name: "Reef".into(),
        head: None,
        folder: None,
        folders: Folders::one("/work/hire-persona/project"),
    };
    let harness = HARNESSES
        .iter()
        .position(|&one| one == text("harness"))
        .unwrap();
    let mut form = Form::new(place, harness, None);
    form.start_models(text("harness"));
    let mut model = params["model"].clone();
    model["service_tiers"] = json!(["standard"]);
    let models = json!({"result": {
        "catalog_version": "1", "runner_module": "thalamus-harness",
        "models": [model]
    }});
    form.finish_models(
        text("harness"),
        crate::wire::head_model::choices(models.to_string().as_bytes()),
    );

    let record: Value = serde_json::from_str(CHOICE_SAMPLE).unwrap();
    let mut read = crate::wire::agent_details::persona_choices_reply(Ok(record["reply"]
        .to_string()
        .into_bytes()))
    .unwrap();
    let (at, row) = read
        .choices
        .iter_mut()
        .enumerate()
        .find(|(_, choice)| matches!(choice.persona.source, PersonaSource::Catalog { .. }))
        .unwrap();
    let PersonaSource::Catalog {
        package: listed, ..
    } = &mut row.persona.source
    else {
        unreachable!()
    };
    // The two recordings use different packages. Keep the listed ID distinct
    // so the test catches a request that sends the ID instead of the package.
    *listed = package.into();
    form.finish_personas(Ok(read));
    assert!(
        form.pick_persona(PersonaAt::Choice(at)),
        "an installed Catalog persona is a hire choice"
    );
    assert!(
        !form.catalog_picked(),
        "the installed choice isn't a proposal's persona"
    );
    assert_eq!(form.blocked(text("purpose"), text("name")), None);
    let (operation, request, _) = form
        .request(text("purpose"), text("name"), || text("request_key").into())
        .expect("an installed Catalog persona can be hired");
    // A project hire names the folder its chat starts in, which this sample,
    // recorded before the form showed one, leaves out.
    let mut expected = sample["request"].clone();
    expected["params"]["start_folder"] = json!("/work/hire-persona/project");
    expected.sort_all_objects();
    assert_eq!(request.body(), serde_json::to_vec(&expected).unwrap());
    assert_eq!(
        operation.kind,
        sample["request"]["method"].as_str().unwrap()
    );
    assert_eq!(operation.target, text("request_key"));
    assert_eq!(operation.choice.as_bytes(), request.body());
    assert_eq!(
        wire::hire_reply(Ok(sample["reply"].to_string().into_bytes())),
        Ok(Hired::Started {
            agent: sample["reply"]["result"]["agent_id"]
                .as_str()
                .unwrap()
                .into()
        })
    );
}

/// Change first on a written persona's proposal hires with the persona as
/// the head wrote it, its digest and its changes; picking a built-in
/// persona leaves all three behind.
#[test]
fn a_changed_written_persona_hire_copies_the_proposal_while_kept() {
    let written = proposed("desktop-pending-compose");
    let decision =
        &case(PERSONA_SAMPLES, "desktop-pending-compose")["reply"]["result"][0]["hireDecision"];
    let mut form = changing(&written, Vec::new());
    assert!(!form.catalog_picked());
    assert!(form.picked_lists().is_empty());
    let (_, request, _) = form
        .request(PURPOSE, "persona-hire", || "key".into())
        .expect("the written persona hires");
    let params = request.params();
    for field in ["persona", "persona_digest", "configuration", "tag"] {
        assert_eq!(params[field], decision[field], "{field}");
    }
    let alfonso = form.persona_rows()[0].0;
    assert!(form.pick_persona(PersonaAt::Choice(alfonso)));
    let (_, request, _) = form
        .request(PURPOSE, "persona-hire", || "key".into())
        .unwrap();
    let params = request.params();
    assert!(params["persona"].is_string());
    assert!(params.get("persona_digest").is_none());
    assert!(params.get("configuration").is_none());
}

/// A proposal on a built-in persona keeps its changes while the person
/// keeps that persona.
#[test]
fn a_changed_built_in_hire_keeps_the_proposals_changes_with_its_persona() {
    let mut proposal = proposed("desktop-pending-compose");
    proposal.persona = Persona::Builtin("swe-head".into());
    proposal.persona_digest = None;
    let mut form = changing(&proposal, Vec::new());
    assert_eq!(
        form.proposal_row(),
        None,
        "a built-in persona is among the choices"
    );
    let (_, request, _) = form
        .request(PURPOSE, "persona-hire", || "key".into())
        .unwrap();
    assert_eq!(request.params()["persona"], "swe-head");
    assert_eq!(
        request.params()["configuration"],
        json!([{"checked": false, "id": "code.read/v1", "kind": "capability"}])
    );
    let other = form
        .persona_rows()
        .iter()
        .find(|(_, choice, _)| choice.persona.id != "swe-head")
        .map(|(at, ..)| *at)
        .expect("another persona to pick");
    assert!(form.pick_persona(PersonaAt::Choice(other)));
    let (_, request, _) = form
        .request(PURPOSE, "persona-hire", || "key".into())
        .unwrap();
    assert!(request.params().get("configuration").is_none());
}

/// The Made of row reads the picked persona once, by its id or a Catalog
/// persona's package, and says why nothing shows for a Catalog persona not
/// installed yet or a persona the head wrote, neither as a failure.
#[test]
fn the_hire_forms_made_of_row_reads_the_picked_persona_once() {
    let mut proposal = proposed("desktop-pending-compose");
    proposal.persona = Persona::Builtin("swe-head".into());
    let mut form = changing(&proposal, Vec::new());
    assert_eq!(form.made_of(), MadeOf::Reading);
    assert_eq!(form.preview_due().as_deref(), Some("swe-head"));
    form.start_preview("swe-head");
    assert_eq!(form.preview_due(), None, "one read at a time");
    let samples: Value = serde_json::from_str(CONFIGURATION).unwrap();
    let reply = serde_json::to_vec(&samples["persona_defaults"]["reply"]).unwrap();
    let read = configuration::preview_reply("swe-head", Ok(reply)).unwrap();
    assert!(form.finish_preview("swe-head", Ok(read.clone())));
    assert!(!form.finish_preview("swe-head", Ok(read.clone())));
    assert_eq!(form.made_of(), MadeOf::Read(&read));
    assert_eq!(form.preview_due(), None);

    let mut catalog = changing(&proposed("catalog-card-with-picks"), Vec::new());
    assert_eq!(
        catalog.preview_due().as_deref(),
        Some("@cortexkit/hire-persona")
    );
    catalog.start_preview("@cortexkit/hire-persona");
    catalog.finish_preview("@cortexkit/hire-persona", Err(NOT_INSTALLED.into()));
    assert_eq!(catalog.made_of(), MadeOf::Words(NOT_INSTALLED, false));
    catalog.finish_preview("@cortexkit/hire-persona", Err("It failed.".into()));
    assert_eq!(catalog.made_of(), MadeOf::Words("It failed.", true));

    let written = changing(&proposed("desktop-pending-compose"), Vec::new());
    assert_eq!(written.preview_due(), None);
    assert_eq!(written.made_of(), MadeOf::Words(COMPOSED_NOT_YET, false));
}

/// A form opened for a Catalog persona hires with its package in either case:
/// installed, when it is picked among Prefrontal's choices, or missing, when
/// the hire that names it installs it. The request is the recorded one.
#[test]
fn a_form_opened_for_a_catalog_persona_names_its_package_installed_or_not() {
    let package = "@cortexkit/hire-persona";
    let recorded = case(PERSONA_SAMPLES, "catalog-app-already")["request"]["params"].clone();
    let other = json!({"id":"swe-head", "title":"Default", "description":"", "selectable":true,"default":true,"source":{"kind":"builtin"}});
    let same = json!({"id":package,"title":"Triage", "description":"", "selectable":true,"source":{"kind":"catalog","package":package,"version":"1.0.0"}});
    for (rows, at, title) in [
        (json!([other]), PersonaAt::Asked, "Asked for"),
        (json!([other, same]), PersonaAt::Choice(1), "Triage"),
    ] {
        let place = Place::project(
            "project-reef",
            "reef",
            Some(Head {
                id: "agent_00000002".into(),
                name: "head".into(),
            }),
            Folders::Private,
        );
        let mut form = Form::new(place, 0, None);
        form.ask_for_persona(package, "Asked for");
        assert_eq!(form.persona_at(), Some(PersonaAt::Asked), "before the list");
        form.finish_personas(crate::wire::agent_details::persona_choices_reply(Ok(
            json!({"result":{"choices": rows}}).to_string().into_bytes(),
        )));
        assert_eq!(form.persona_at(), Some(at));
        assert_eq!(form.persona().unwrap().persona.title, title);
        assert_eq!(form.asked_row().is_some(), at == PersonaAt::Asked);
        let body = json!({"result": {"catalog_version": "1", "runner_module": "thalamus-harness",
            "models": [{"provider": "anthropic", "model": "claude-opus-4-7", "service_tiers": ["standard"]}]}});
        let models = crate::wire::head_model::choices(&serde_json::to_vec(&body).unwrap());
        form.finish_models(OPENCODE, models);
        let (_, hire, _) = form
            .request(
                "Triage new GitHub issues for this project.",
                "catalog-app",
                || "catalog-app".into(),
            )
            .expect("one press hires");
        assert_eq!(*hire.params(), recorded);

        // The person may pick another persona, and come back to this one.
        assert!(form.pick_persona(PersonaAt::Choice(0)));
        assert!(form.pick_persona(at));
    }
}
