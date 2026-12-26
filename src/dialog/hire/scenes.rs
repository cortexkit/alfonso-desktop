//! Pictures of hiring, drawn from Prefrontal's pinned `hire-app-v1` and
//! `hire-persona-v1` samples with no link: the form, the steps, a head's
//! proposals with each kind of persona, and where hiring starts in
//! Projects. Nothing here sends.

use alfonso_core::panes::hire::{self as rules, Making, PersonaAt};
use alfonso_core::wire::agent_details::{PersonaSource, persona_choices_reply};
use alfonso_core::wire::hire::{self as wire, Answer, Decision, Hired, Placement, Step};
use cortexkit_agent_identity::FleetAgentRole;
use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use super::{Page, opened_mut};
use crate::Scene;
use crate::state::App;

const SAMPLES: &str = include_str!("../../../fixtures/hire-app-v1/samples.json");
const PERSONA_SAMPLES: &str = include_str!("../../../fixtures/hire-persona-v1.10/samples.json");
const CONFIGURATION: &str = include_str!("../../../fixtures/agent-configuration-v1.5/samples.json");
pub(super) const LISTED_PERSONAS: &str =
    include_str!("../../../fixtures/agent-persona-v1/choices-without-agent.json");

/// Registered in `scene_table.rs`.
pub(crate) const SCENES: &[Scene] = &[
    ("hire-places-story-project", places_project),
    ("hire-places-story-workspace", places_workspace),
    ("hire-places-story-workspace-none", places_workspace_none),
    ("hire-story-form", form),
    ("hire-story-cto", cto),
    ("hire-story-making", making),
    ("hire-story-failed", failed),
    ("hire-story-tried-again", tried_again),
    ("hire-story-proposal", proposal),
    ("hire-story-decline", decline),
    ("hire-story-decline-refused", decline_refused),
    ("hire-story-declined", declined),
    ("hire-story-retire", retire),
    ("hire-persona-none", proposal),
    ("hire-persona-catalog", persona_catalog),
    ("hire-persona-catalog-none", persona_catalog_none),
    ("hire-persona-catalog-long", persona_catalog_long),
    ("hire-persona-compose", persona_compose),
    ("hire-persona-compose-read", persona_compose_read),
    ("hire-form-made-of", form_made_of),
    ("hire-form-made-of-page", form_made_of_page),
    ("hire-form-catalog", form_catalog),
    ("hire-form-installed-catalog", form_installed_catalog),
    ("hire-form-installed-catalog-refused", form_catalog_refused),
    ("hire-form-compose", form_compose),
    ("hire-form-models", models_dialog),
    ("hire-form-models-paid", models_dialog_paid),
    ("hire-form-models-labelled", models_labelled),
    ("hire-form-models-labelled-picked", models_labelled_picked),
    ("hire-form-model-effort", model_effort),
    ("hire-heads-you", heads_you),
    ("hire-heads-under", heads_under),
    ("hire-heads-menu", heads_menu),
    ("hire-form-avatar-picker", form_avatar_picker),
    ("hire-start-normal", start_normal),
    ("hire-start-menu", start_menu),
    ("hire-start-chosen", start_chosen),
    ("hire-start-one", start_one),
    ("hire-start-none", start_none),
    ("hire-start-removed", start_removed),
    ("hire-start-reading", start_reading),
    ("hire-start-long", start_long),
    ("hire-start-long-menu", start_long_menu),
    ("hire-start-proposal", start_proposal),
    ("hire-start-change-first", start_change_first),
    ("hire-start-paired-proposal", start_paired_proposal),
    ("hire-start-paired-change-first", start_paired_change_first),
    ("hire-computer-choice", computer_choice),
    ("hire-computer-choice-menu", computer_choice_menu),
    ("hire-computer-only-there", computer_only_there),
    ("hire-computer-there", computer_there),
    ("hire-computer-lost", computer_lost),
    ("hire-computer-away", computer_away),
    ("hire-computer-unapproved", computer_unapproved),
    ("hire-computer-left-out", computer_left_out),
    ("hire-computer-long", computer_long),
    ("hire-computer-namesakes", |s| computer_namesakes(s, false)),
    ("hire-computer-namesakes-menu", |s| {
        computer_namesakes(s, true)
    }),
    ("hire-computer-namesakes-long", computer_namesake_long),
    ("hire-computer-making", computer_making),
    ("hire-computer-no-answer", computer_no_answer),
];

pub(crate) fn sample(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).expect("the tagged samples");
    samples[name].clone()
}

fn reply(name: &str) -> Vec<u8> {
    serde_json::to_vec(&sample(name)["reply"]).expect("a sample reply")
}

/// What the pictures' heads are in charge of, in the words the samples use.
const PURPOSE: &str = "Triage new GitHub issues for this project.";

/// The Projects place as its own pictures show it, with phrasebook's
/// hires in charge of what the samples name.
fn places(s: &mut App, scene: &str) {
    crate::panes::projects::scene(s, scene);
    s.windows.scene_mut().gate.look_only();
    let mut hires: Vec<String> = s
        .data
        .fleet
        .agents
        .values()
        .filter(|agent| agent.role == FleetAgentRole::Hiree)
        .map(|agent| agent.agent_id.clone())
        .collect();
    // The fleet is held by id in no order; a picture must come out the same
    // each time.
    hires.sort();
    let (details, _) = alfonso_core::wire::details::details(&reply("details-supervised-alfonso"))
        .expect("the sampled details");
    for (at, id) in hires.into_iter().enumerate() {
        let mut held = details.clone();
        if at % 2 == 1 {
            held.purpose = Some("Slow pages: finds why the cake page loads late.".into());
        }
        s.data.details.by_agent.insert(id, held);
    }
}

fn places_project(s: &mut App) {
    places(s, "");
}

fn places_workspace(s: &mut App) {
    places(s, "workspace");
}

fn places_workspace_none(s: &mut App) {
    places(s, "workspace");
    crate::shown::Shown::quiet(&mut s.data.fleet)
        .agents
        .retain(|_, agent| agent.role != FleetAgentRole::WorkspaceHead);
}

/// The models routing lists for a harness, as its reply has them.
fn models() -> Result<alfonso_core::wire::head_model::Choices, String> {
    let models: Vec<_> = [
        ("anthropic", "claude-opus-4-7"),
        ("anthropic", "claude-sonnet-4-5"),
        ("openai", "gpt-5"),
    ]
    .into_iter()
    .map(|(provider, model)| json!({"provider": provider, "model": model, "service_tiers": ["standard"]}))
    .collect();
    let body = json!({"result": {"catalog_version": "1", "runner_module": "thalamus-harness", "models": models}});
    alfonso_core::wire::head_model::choices(&serde_json::to_vec(&body).unwrap())
}

/// Fills the open form's reads from the samples, as they would answer, and
/// gives it the same avatar each time, drawn at once: a picture must come
/// out the same each time, and keeps only its first frames.
pub(crate) fn answered(s: &mut App) {
    let window = s.windows.first_id();
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let personas = alfonso_core::wire::agent_details::persona_choices_reply(Ok(reply(
        "persona-choices-before-hire",
    )));
    opened.form.personas.start();
    opened.form.finish_personas(personas);
    let harness = opened.form.harness();
    opened.form.start_models(harness);
    opened.form.finish_models(harness, models());
    picture_avatar(opened);
}

/// Gives the form the same avatar each time, drawn at once: a picture must
/// come out the same each time, and keeps only its first frames.
fn picture_avatar(opened: &mut super::Opened) {
    if let Some(avatar) = crate::dialog::import049::art::random(Some(37)) {
        opened.form.pick_avatar(avatar);
    }
    let wanted = super::wanted_art(opened);
    opened.art.draw_now(wanted, 2.);
}

fn open_form(s: &mut App) {
    places(s, "");
    crate::dialog::hire::open_project(s, "mc", &mut Tx::default());
    answered(s);
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        opened.purpose = TextEdit::new(PURPOSE);
    }
}

fn form(s: &mut App) {
    open_form(s);
}

/// The filled-in form with the harness `name` picked and a model it runs.
pub(crate) fn on_harness(s: &mut App, name: &str) {
    open_form(s);
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        opened.name = TextEdit::new("reef");
        let at = rules::HARNESSES
            .iter()
            .position(|one| *one == name)
            .expect("a harness the form offers");
        opened.form.pick_harness(at);
        let list = crate::dialog::agent_scenes::billed_choices(
            crate::dialog::agent_scenes::LABELLED_MODELS,
        );
        opened.form.finish_models(rules::HARNESSES[at], Ok(list));
    }
}

/// The form with the creature picker open in its Avatar row.
fn form_avatar_picker(s: &mut App) {
    open_form(s);
    super::avatar::scene(s);
}

fn form_installed_catalog(s: &mut App) {
    open_form(s);
    let opened = opened_mut(s, s.windows.first_id()).unwrap();
    let listed = super::super::agent_scenes::value(LISTED_PERSONAS);
    let choices = persona_choices_reply(Ok(listed["reply"].to_string().into_bytes()));
    opened.form.finish_personas(choices);
    let at = opened
        .form
        .persona_rows()
        .into_iter()
        .find(|(_, choice, _)| matches!(choice.persona.source, PersonaSource::Catalog { .. }))
        .unwrap()
        .0;
    opened.form.pick_persona(PersonaAt::Choice(at));
    preview(s);
}

fn form_catalog_refused(s: &mut App) {
    form_installed_catalog(s);
    // The approval sample carries the same refusal code as a direct hire
    // whose persona needs install choices; the scene does not send a write.
    let samples = super::super::agent_scenes::value(PERSONA_SAMPLES);
    let code = samples["catalog-approve-picks-required"]["reply"]["code"]
        .as_str()
        .unwrap();
    let opened = opened_mut(s, s.windows.first_id()).unwrap();
    opened.form.refuse(rules::refusal(
        code,
        None,
        &opened.name.text,
        opened.form.harness(),
        "",
        None,
    ));
}

/// The form as the start page opens it: with that page's own `models`, and
/// what Prefrontal answers about the persona `package` while it isn't
/// installed on this computer.
pub(crate) fn from_the_start_page(
    s: &mut App,
    package: &str,
    models: alfonso_core::wire::head_model::Choices,
) {
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        let words = alfonso_core::wire::agent_configuration::NOT_INSTALLED;
        opened.form.finish_preview(package, Err(words.into()));
        let harness = opened.form.harness();
        opened.form.finish_models(harness, Ok(models));
    }
}

/// Fills the hire form open in the first window as the hire pictures fill
/// it: its reads answered, its avatar drawn, and what it is in charge of
/// typed. New Alfonso's last step is drawn this way too.
pub(crate) fn fill_for_picture(s: &mut App) {
    answered(s);
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        opened.purpose = TextEdit::new(PURPOSE);
    }
}

pub(crate) fn empty_models(s: &mut App, reason: alfonso_core::wire::head_model::EmptyReason) {
    if let Some(opened) = opened_mut(s, s.windows.first_id()) {
        let harness = opened.form.harness();
        opened.form.resume_models();
        opened.form.finish_models(
            harness,
            Ok(alfonso_core::wire::head_model::Choices {
                catalog_version: "41".into(),
                runner_module: "example-picker".into(),
                models: vec![],
                empty_reason: Some(reason),
            }),
        );
    }
}

/// The same, with the words a personal assistant's hire into a project
/// with no folder is filled with.
pub(crate) fn fill_for_no_folder(s: &mut App) {
    answered(s);
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        opened.purpose = TextEdit::new("Keep my calendar, mail and errands in order.");
        opened.name = TextEdit::new("Robin");
    }
}

/// "Choose a model" open over the form, on a list with the plan's models and
/// some paid per use; the form holds a paid one when `paid`.
fn models_over(s: &mut App, paid: bool) {
    open_form(s);
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        let mut list = models().expect("the scene's models");
        let mut more: alfonso_core::wire::head_model::Choices = serde_json::from_value(json!({
            "catalog_version": "1", "runner_module": "thalamus-harness",
            "models": crate::dialog::agent_scenes::paid_models(),
        }))
        .expect("the paid models read");
        list.models.append(&mut more.models);
        list.models
            .sort_by(|a, b| (&a.provider, &a.model).cmp(&(&b.provider, &b.model)));
        let harness = opened.form.harness();
        opened.form.finish_models(harness, Ok(list));
        if paid {
            // OpenRouter's Qwen3 Coder, seventh in routing's list by
            // provider and model.
            opened.form.pick_model(6);
        }
    }
    super::draw::open_models(s, &mut Tx::default());
}

fn models_dialog(s: &mut App) {
    models_over(s, false);
}

fn models_dialog_paid(s: &mut App) {
    models_over(s, true);
}

/// The form on a list where OpenAI and OpenAI Platform both offer GPT-6
/// Luna, with the model at `at` of routing's list picked: 2 is OpenAI's, on
/// the plan, and 3 OpenAI Platform's, billed by the token.
fn models_labelled_at(s: &mut App, at: usize) {
    open_form(s);
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        let list = crate::dialog::agent_scenes::billed_choices(
            crate::dialog::agent_scenes::LABELLED_MODELS,
        );
        let harness = opened.form.harness();
        opened.form.finish_models(harness, Ok(list));
        opened.form.pick_model(at);
    }
}

fn models_labelled(s: &mut App) {
    models_labelled_at(s, 2);
}

fn models_labelled_picked(s: &mut App) {
    models_labelled_at(s, 3);
}

fn model_effort(s: &mut App) {
    open_form(s);
    let window = s.windows.first_id();
    let opened = opened_mut(s, window).expect("the hire form");
    let mut list = models().expect("the scene's models");
    list.models.push(
        serde_json::from_value(json!({
            "provider": "anthropic", "model": "claude-opus-5-5",
            "variants": ["low", "high"], "service_tiers": ["standard"],
        }))
        .expect("the scene's model with effort"),
    );
    opened.form.finish_models(opened.form.harness(), Ok(list));
    let pick = alfonso_core::wire::head_model::Selection {
        variant: Some("high".into()),
        ..alfonso_core::wire::head_model::Selection::plain("anthropic", "claude-opus-5-5")
    };
    assert!(opened.form.pick_selection(&pick));
}

fn cto(s: &mut App) {
    places(s, "workspace");
    crate::dialog::hire::open_cto(s, "ck", &mut Tx::default());
    answered(s);
}

/// A workspace head's form as it opens from the Bakehouse workspace's page,
/// which has Juno among its heads: no name yet, and reporting to the person.
fn heads_you(s: &mut App) {
    use crate::panes::projects::{SampleHead, place_heads};
    places(s, "workspace");
    place_heads(
        s,
        ("ck", "Bakehouse"),
        &[SampleHead::workspace("Theodore", "Juno", None)],
    );
    crate::dialog::hire::open_cto(s, "ck", &mut Tx::default());
    answered(s);
}

/// The same form with Juno picked in Reports to.
fn heads_under(s: &mut App) {
    heads_you(s);
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        opened
            .form
            .pick_reports_to(Some(alfonso_core::panes::hire::Head {
                id: "Theodore".into(),
                name: "Juno".into(),
            }));
    }
}

/// The same form with Reports to's menu open over it.
fn heads_menu(s: &mut App) {
    heads_you(s);
    super::open_reports_to(s, &mut Tx::default());
}

/// The form after its one press, with Prefrontal's answer `answer` or none
/// yet.
fn made(s: &mut App, answer: Option<Result<Hired, alfonso_core::wire::agent_details::Failure>>) {
    open_form(s);
    let window = s.windows.first_id();
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let head = opened
        .form
        .place
        .head
        .as_ref()
        .map(|head| head.name.clone());
    let Some((_, request, name)) =
        opened
            .form
            .request(&opened.purpose.text, &opened.name.text, || "hiree".into())
    else {
        return;
    };
    let mut making = Making::new(name, request.clone(), head);
    if let Some(answer) = answer {
        making.finish(&request, answer);
    }
    opened.page = Page::Making(Box::new(making));
}

fn making(s: &mut App) {
    made(s, None);
}

fn failed(s: &mut App) {
    let sampled = wire::hire_reply(Ok(reply("hire-runner-unsupported")));
    assert!(matches!(
        sampled,
        Ok(Hired::Failed {
            step: Step::Chat,
            ..
        })
    ));
    made(s, Some(sampled));
}

/// The first note failed for a cause Prefrontal names, and it tries again.
fn tried_again(s: &mut App) {
    let mut failed = sample("hire-first-note-failed")["reply"].clone();
    failed["result"]["detail"] =
        "The word-guard module didn't answer in time. Try again in a minute.".into();
    made(
        s,
        Some(wire::hire_reply(Ok(failed.to_string().into_bytes()))),
    );
    let status = serde_json::from_value(serde_json::json!({
        "state": "failed", "code": "note_failed", "text": "Its first note didn't arrive.",
        "retrying": true,
    }))
    .expect("a start status");
    let first = s.windows.first_id();
    if let Some(opened) = super::opened_mut(s, first)
        && let Page::Making(making) = &mut opened.page
    {
        making.hear(
            "agent_00000004",
            Some(&alfonso_core::wire::start_status::StartNews::Not(status)),
        );
    }
}

/// A head's open proposal from the samples, filed by phrasebook's head
/// and placed in phrasebook, open in the ask's dialog.
fn open_proposal(s: &mut App, at: usize) {
    open_listed(s, &reply("ask-list-open-proposals"), at);
}

/// The open proposal `at` of a sampled list of open asks, `list`, as
/// [`open_proposal`] places it.
fn open_listed(s: &mut App, list: &[u8], at: usize) {
    places(s, "");
    open_listed_at(s, list, at, 0);
}

/// The same, in the window's registry as it stands, with the folder the
/// proposal froze, if it froze one, made phrasebook's folder at
/// `folder`, as it would be.
fn open_listed_at(s: &mut App, list: &[u8], at: usize, folder: usize) {
    let row = listed_proposal(s, list, at, mc_folder(s, folder));
    let id = row.ask.id.clone();
    s.model.asks.push(row.ask.clone());
    crate::shown::Shown::quiet(&mut s.data.asks).apply(alfonso_core::wire::snapshot::Update::All {
        rows: vec![row],
        at: None,
    });
    crate::panes::ask_dialog::proposal::full_listing(&mut s.data, None);
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
}

/// Set the sample's project and folder before decoding. The controls check
/// the full decision in the list of pending proposals, not just the visible ask.
fn listed_proposal(
    s: &App,
    list: &[u8],
    at: usize,
    folder: Option<String>,
) -> alfonso_core::wire::asks::Pending {
    let mut list: Value = serde_json::from_slice(list).expect("the sampled list");
    let mut proposal = list["result"][at].take();
    let head = s
        .model
        .agents
        .iter()
        .find(|agent| agent.name == "Mae")
        .map(|agent| agent.id.clone())
        .unwrap_or_default();
    proposal["askerAgentID"] = json!(head);
    proposal["askedAt"] = json!(s.model.now - 2 * 60_000);
    let decision = &mut proposal["hireDecision"];
    if decision["action"] == "retire" {
        // The first hire by id, so the picture is the same each time.
        let hire = s
            .data
            .fleet
            .agents
            .values()
            .filter(|agent| agent.role == FleetAgentRole::Hiree)
            .map(|agent| &agent.agent_id)
            .min()
            .expect("a sample hire");
        decision["agentId"] = json!(hire);
    } else {
        decision["placement"]["project_id"] = json!("mc");
        if decision.get("start_folder").is_some() {
            if let Some(folder) = folder {
                decision["start_folder"] = json!(folder);
            } else {
                decision.as_object_mut().unwrap().remove("start_folder");
            }
        }
    }
    let list = serde_json::to_vec(&json!({"result": [proposal]})).expect("a list");
    let (mut rows, _) = alfonso_core::wire::asks::pending(&list).expect("the sampled proposal");
    let mut row = rows.pop().expect("one proposal");
    row.ask.agent = head;
    row
}

fn proposal(s: &mut App) {
    open_proposal(s, 0);
}

/// The reply the samples' decline carries, as the person would see it in
/// the field: the sample sends it with spaces round it, which Prefrontal
/// trims.
fn sampled_reply() -> String {
    sample("ask-decline-with-reply")["request"]["params"]["reply"]
        .as_str()
        .expect("the sampled reply")
        .trim()
        .to_owned()
}

/// After Decline: the field for a reply to the head, written in.
fn decline(s: &mut App) {
    open_proposal(s, 0);
    crate::panes::ask_dialog::proposal::scene_replying(s, &sampled_reply());
}

/// The field's Decline refused by Prefrontal, as the samples record it: the
/// words stay in the field for another press.
fn decline_refused(s: &mut App) {
    open_proposal(s, 0);
    let refusal = sample("ask-approve-with-reply-refused")["reply"].clone();
    let refused = wire::answer_reply(Err(subc_client_rs::CallError::Module(
        serde_json::from_value(refusal).expect("the sampled refusal"),
    )))
    .expect_err("the sample is a refusal");
    crate::panes::ask_dialog::proposal::scene_refused(s, &sampled_reply(), refused);
}

/// The card once Prefrontal took the decline.
fn declined(s: &mut App) {
    open_proposal(s, 0);
    crate::panes::ask_dialog::scene_answered(s, Answer::Decline);
}

fn retire(s: &mut App) {
    open_proposal(s, 1);
}

fn persona_reply(name: &str) -> Vec<u8> {
    let samples: Value = serde_json::from_str(PERSONA_SAMPLES).expect("the tagged samples");
    serde_json::to_vec(&samples[name]["reply"]).expect("a sample reply")
}

/// What Prefrontal's configuration samples say a fresh hire on the
/// built-in persona is made of.
fn persona_defaults() -> alfonso_core::wire::agent_configuration::Configuration {
    let samples: Value = serde_json::from_str(CONFIGURATION).expect("the tagged samples");
    let reply = serde_json::to_vec(&samples["persona_defaults"]["reply"]).expect("a sample reply");
    let id = samples["persona_defaults"]["request"]["params"]["personaId"]
        .as_str()
        .expect("a persona id in the defaults sample");
    alfonso_core::wire::agent_configuration::preview_reply(id, Ok(reply))
        .expect("the sampled defaults")
}

/// Mae's proposal of a hire on the Catalog persona, as its card shows it
/// before anything is picked.
fn persona_catalog_none(s: &mut App) {
    open_listed(s, &persona_reply("catalog-card-with-picks"), 0);
}

/// The Catalog persona's card with two calendars and a room picked.
fn persona_catalog(s: &mut App) {
    persona_catalog_none(s);
    for (list, option) in [
        ("calendar", "also-bound"),
        ("calendar", "cal-shared"),
        ("digest", "room-planning"),
    ] {
        crate::panes::ask_dialog::proposal::scene_pick(s, list, option);
    }
}

/// Mae's proposal of a hire on a persona it wrote, with what it changed
/// from that persona's own choices named by the titles Mae's own
/// configuration gives them.
fn persona_compose(s: &mut App) {
    open_listed(s, &persona_reply("desktop-pending-compose"), 0);
    let head = s
        .model
        .agents
        .iter()
        .find(|agent| agent.name == "Mae")
        .map(|agent| agent.id.clone())
        .unwrap_or_default();
    crate::shown::Shown::quiet(&mut s.data.configurations).set(&head, Ok(persona_defaults()));
}

/// The written persona's card with its text opened under its row, as Read…
/// opens it, before its words are read.
fn persona_compose_read(s: &mut App) {
    persona_compose(s);
    crate::panes::ask_dialog::set_reading(s, Some(0), None);
}

/// The form with what the persona picked is made of read.
fn form_made_of(s: &mut App) {
    open_form(s);
    preview(s);
}

/// Takes the sampled defaults as the open form's read of its persona.
fn preview(s: &mut App) {
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window)
        && let Some(persona) = opened.form.preview_due()
    {
        opened.form.start_preview(&persona);
        opened.form.finish_preview(&persona, Ok(persona_defaults()));
    }
}

/// See… on the form's Made of row: the configuration page, only to read.
fn form_made_of_page(s: &mut App) {
    form_made_of(s);
    let window = s.windows.first_id();
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let persona = opened
        .form
        .persona()
        .map(|choice| choice.persona.title.clone());
    let page = crate::dialog::persona_config::Opened::preview(
        &opened.name.text,
        persona,
        persona_defaults(),
    );
    crate::dialog::persona_config::cover(s, page, super::SEE, &mut Tx::default());
}

/// Change first on the proposal the sampled list `name` carries, with the
/// card's picks `picked`.
fn changed(s: &mut App, name: &str, picked: Vec<(String, Vec<String>)>) {
    places(s, "");
    let (rows, _) =
        alfonso_core::wire::asks::pending(&persona_reply(name)).expect("the sampled proposals");
    let Some(Decision::Hire(mut proposed)) = rows[0].ask.hire.clone() else {
        return;
    };
    proposed.placement = Some(Placement::Hire {
        project: "mc".into(),
    });
    if proposed.start_folder.is_some() {
        proposed.start_folder = mc_folder(s, 0);
    }
    crate::dialog::hire::open_changed(
        s,
        &rows[0].ask.id,
        &proposed,
        "Mae",
        picked,
        &mut Tx::default(),
    );
    answered(s);
}

/// Change first on the Catalog persona's card with its picks made: the
/// form holds Hire back and says why.
fn form_catalog(s: &mut App) {
    let picked = vec![
        (
            "Calendars this pack may read".to_owned(),
            vec!["Work calendar".to_owned(), "Shared calendar".to_owned()],
        ),
        (
            "Room for the daily digest".to_owned(),
            vec!["Planning".to_owned()],
        ),
    ];
    changed(s, "catalog-card-with-picks", picked);
    let refused = alfonso_core::wire::agent_configuration::NOT_INSTALLED;
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window)
        && let Some(persona) = opened.form.preview_due()
    {
        opened.form.start_preview(&persona);
        opened.form.finish_preview(&persona, Err(refused.into()));
    }
}

/// Change first on the written persona's card.
fn form_compose(s: &mut App) {
    changed(s, "desktop-pending-compose", Vec::new());
}

/// The Catalog persona's card with long words wherever a name or a label
/// goes, to see what gives way.
fn persona_catalog_long(s: &mut App) {
    let long = "a-persona-whose-package-name-runs-on-far-longer-than-any-row-was-drawn-for";
    let mut list: Value = serde_json::from_slice(&persona_reply("catalog-card-with-picks"))
        .expect("the sampled card");
    let decision = &mut list["result"][0]["hireDecision"];
    decision["persona"]["package"] = json!(format!("@cortexkit/{long}"));
    decision["persona"]["version"] = json!("1.0.0-preview.20240101+build.42");
    for section in decision["picks"]["sections"]
        .as_array_mut()
        .expect("the sampled lists")
    {
        let label = section["label"].as_str().unwrap_or_default().to_owned();
        section["label"] = json!(format!(
            "{label}, every one of them, wherever they are kept and however they are shared"
        ));
        for option in section["options"]
            .as_array_mut()
            .expect("the sampled options")
        {
            let label = option["label"].as_str().unwrap_or_default().to_owned();
            option["label"] = json!(format!(
                "{label} with a name that goes on well past the width of the card it sits in"
            ));
        }
    }
    open_listed(s, &serde_json::to_vec(&list).expect("a list"), 0);
    crate::panes::ask_dialog::proposal::scene_pick(s, "calendar", "also-bound");
}

/* ------------------------------------------------------------ starts in */

/// The folders the pictures of where a hire starts give phrasebook.
const DESIGN_FOLDERS: [&str; 3] = ["/work/phrasebook", "/work/website", "/work/docs"];

/// Gives phrasebook `paths` for its folders in the registry, each
/// approved, in this order; `rootless` marks it made with no folder.
fn mc_folders(s: &mut App, paths: &[&str], rootless: bool) {
    let Some(list) = s.data.projects.registry.as_mut() else {
        return;
    };
    let Some(project) = list
        .projects
        .iter_mut()
        .flatten()
        .find(|project| project.id() == Some("mc"))
    else {
        return;
    };
    let records: Vec<Value> = paths
        .iter()
        .map(|path| json!({"root": path, "approval": {"state": "approved"}}))
        .collect();
    *project = serde_json::from_value(json!({
        "projectId": "mc",
        "name": project.name,
        "workspaceId": project.workspace_id,
        "roots": paths,
        "rootRecords": records,
        "rootless": rootless,
    }))
    .expect("a registry row");
}

/// phrasebook's folder at `at` as the registry lists it.
fn mc_folder(s: &App, at: usize) -> Option<String> {
    match crate::dialog::hire::project_place(s, "mc")?.folders {
        rules::Folders::Listed(folders) => folders.get(at).cloned(),
        _ => None,
    }
}

/// The form for a hire into phrasebook once its folders are `paths`.
fn start_form(s: &mut App, paths: &[&str], rootless: bool) {
    places(s, "");
    mc_folders(s, paths, rootless);
    crate::dialog::hire::open_project(s, "mc", &mut Tx::default());
    fill_for_picture(s);
}

/// The form on the first of three folders, with Change… beside it.
fn start_normal(s: &mut App) {
    start_form(s, &DESIGN_FOLDERS, false);
}

/// The same with Change… pressed: the three folders open in the row, the
/// first checked and Default, and Hire held back.
fn start_menu(s: &mut App) {
    start_normal(s);
    super::open_folders(s, &mut Tx::default());
}

/// The second folder chosen from the list.
fn start_chosen(s: &mut App) {
    start_menu(s);
    super::choose_folder(s, 1, &mut Tx::default());
}

/// A project with one folder: no list to choose from.
fn start_one(s: &mut App) {
    start_form(s, &DESIGN_FOLDERS[..1], false);
}

/// A project made with no folder: it starts in a private folder.
fn start_none(s: &mut App) {
    start_form(s, &[], true);
}

/// The folder chosen left the project while the form was open: its path
/// stays in sight, and Hire waits for another.
fn start_removed(s: &mut App) {
    start_form(
        s,
        &["/work/old-site", "/work/phrasebook", "/work/website"],
        false,
    );
    mc_folders(s, &DESIGN_FOLDERS, false);
    let window = s.windows.first_id();
    super::follow_folders(s, window);
}

/// Change first before the registry has answered: the folders are on
/// their way, and Hire waits for them.
fn start_reading(s: &mut App) {
    places(s, "");
    s.data.projects.registry = None;
    let (rows, _) = alfonso_core::wire::asks::pending(&reply("ask-list-open-proposals"))
        .expect("the sampled proposals");
    let Some(Decision::Hire(mut proposed)) = rows[0].ask.hire.clone() else {
        return;
    };
    proposed.placement = Some(Placement::Hire {
        project: "mc".into(),
    });
    crate::dialog::hire::open_changed(
        s,
        &rows[0].ask.id,
        &proposed,
        "Mae",
        Vec::new(),
        &mut Tx::default(),
    );
    fill_for_picture(s);
}

/// Folders whose paths run longer than the row, in the ways each system
/// writes them, to see them wrap whole.
const LONG_FOLDERS: [&str; 3] = [
    "/Users/ada/Projects/a-folder-whose-name-runs-on-far-longer-than-any-row-was-drawn-for/site",
    "C:\\Users\\ada\\Documents\\A folder with spaces whose name also runs on and on\\website",
    "\\\\nas\\share\\projects\\docs",
];

fn start_long(s: &mut App) {
    start_form(s, &LONG_FOLDERS, false);
}

fn start_long_menu(s: &mut App) {
    start_long(s);
    super::open_folders(s, &mut Tx::default());
}

/// Mae's proposal, which froze phrasebook's second folder: the card says
/// where the chat starts under In.
fn start_proposal(s: &mut App) {
    places(s, "");
    mc_folders(s, &DESIGN_FOLDERS, false);
    open_listed_at(s, &reply("ask-list-open-proposals"), 0, 1);
}

/// Change first on that proposal: the form opens on the folder it froze,
/// not on the first.
fn start_change_first(s: &mut App) {
    places(s, "");
    mc_folders(s, &DESIGN_FOLDERS, false);
    let (rows, _) = alfonso_core::wire::asks::pending(&reply("ask-list-open-proposals"))
        .expect("the sampled proposals");
    let Some(Decision::Hire(mut proposed)) = rows[0].ask.hire.clone() else {
        return;
    };
    proposed.placement = Some(Placement::Hire {
        project: "mc".into(),
    });
    proposed.start_folder = Some(DESIGN_FOLDERS[1].into());
    crate::dialog::hire::open_changed(
        s,
        &rows[0].ask.id,
        &proposed,
        "Mae",
        Vec::new(),
        &mut Tx::default(),
    );
    fill_for_picture(s);
}

/* ----------------------------------------------------- paired starts in */

/// The paired computer the paired pictures say filed Mae's proposal. Its id
/// and its name are sample data only. Its link answers nothing: a picture
/// reads and sends nothing.
const PAIRED: &str = "sample-paired-computer";
const PAIRED_NAME: &str = "Workshop";

/// Pairs this computer with [`PAIRED`], which the computer list names
/// `name`, or lists with no name.
fn pair(s: &mut App, name: Option<&str>) {
    s.data.scene_paired(PAIRED);
    name_computer(s, name);
}

/// The computer list as it names [`PAIRED`]: `name`, or no name.
fn name_computer(s: &mut App, name: Option<&str>) {
    use alfonso_core::wire::computers::{Device, Inventory};
    s.data.computers.inventory = Some(Inventory {
        fingerprint: None,
        name: None,
        unpaired_hub: None,
        local_network_refused: false,
        devices: vec![Device {
            fingerprint: PAIRED.into(),
            name: name.map(str::to_owned),
            platform: None,
            class: "computer".into(),
            trust: None,
            tunnel: "established".into(),
            carrier: None,
            last_seen: None,
            shares: None,
            remote_pairing: None,
            vault_held: None,
            pairing_release_build: None,
            proof: None,
            hub_conflict: None,
            ..Device::default()
        }],
        ..Inventory::default()
    });
}

/// phrasebook as the paired computer's projects list gives it: the
/// pictures' three folders, each approved there.
fn paired_projects() -> alfonso_core::wire::projects::PairedListing {
    let records: Vec<Value> = DESIGN_FOLDERS
        .iter()
        .map(|path| json!({"root": path, "approval": {"state": "approved"}}))
        .collect();
    let body = json!({"result": {"projects": [{
        "projectId": "mc",
        "name": "phrasebook",
        "roots": DESIGN_FOLDERS,
        "rootRecords": records,
    }]}});
    alfonso_core::wire::projects::paired_listing(&serde_json::to_vec(&body).expect("a list"))
        .expect("the paired projects")
}

/// The personas the paired computer offers, as the samples have them.
fn paired_personas() -> Result<
    alfonso_core::wire::agent_details::PersonaChoices,
    alfonso_core::wire::agent_details::Failure,
> {
    persona_choices_reply(Ok(reply("persona-choices-before-hire")))
}

/// Mae's proposal, open in the first window, as the paired computer
/// `name` lists it: the sampled proposal, filed by Mae two minutes ago into
/// phrasebook, starting in its second folder, with the card's reads
/// answered from that computer.
fn paired_proposal(s: &mut App, name: Option<&str>) {
    use crate::source::agent_dialogs::hire::Answer as Answered;
    places(s, "");
    // This computer's own phrasebook, with the same id and its folders,
    // stays behind the dialog as in the pictures of a proposal made here.
    // The paired card never reads it.
    mc_folders(s, &DESIGN_FOLDERS, false);
    pair(s, name);
    let row = listed_proposal(
        s,
        &reply("ask-list-open-proposals"),
        0,
        Some(DESIGN_FOLDERS[1].into()),
    );
    let id = row.ask.id.clone();
    s.model.asks.push(row.ask.clone());
    crate::shown::Shown::quiet(&mut s.data.asks).apply_there(
        PAIRED,
        alfonso_core::wire::snapshot::Update::All {
            rows: vec![row],
            at: None,
        },
    );
    crate::panes::ask_dialog::proposal::full_listing(&mut s.data, Some(PAIRED));
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    crate::panes::ask_dialog::proposal::scene_paired_reads(
        s,
        vec![
            Answered::Enumerated(Ok(paired_projects())),
            Answered::Personas(paired_personas()),
        ],
    );
}

/// Change first on that proposal: the form reads from the paired computer,
/// which answers all but what the persona is made of, still on its way.
fn paired_change_first(s: &mut App, name: Option<&str>) {
    use crate::source::agent_dialogs::hire::{Answer as Answered, Call, Reply};
    paired_proposal(s, name);
    crate::panes::ask_dialog::proposal::scene_change_first(s);
    let window = s.windows.first_id();
    // Answering the personas makes the models due, so ask again until the
    // form wants nothing more.
    for _ in 0..4 {
        let Some(opened) = opened_mut(s, window) else {
            return;
        };
        let calls = opened.paired_calls();
        if calls.is_empty() {
            break;
        }
        for (opening, call) in calls {
            let answer = match call {
                Call::Enumerate => Answered::Enumerated(Ok(paired_projects())),
                Call::Personas => Answered::Personas(paired_personas()),
                Call::Models(harness) => Answered::Models(harness, models()),
                _ => continue,
            };
            super::answered(s, window, Reply { opening, answer }, &mut Tx::default());
        }
    }
    if let Some(opened) = opened_mut(s, window) {
        picture_avatar(opened);
        opened.purpose = TextEdit::new(PURPOSE);
    }
}

/// Mae's proposal filed on the paired computer Workshop: the card names
/// Workshop first under its title.
fn start_paired_proposal(s: &mut App) {
    paired_proposal(s, Some(PAIRED_NAME));
}

/// Change first on it: the form names Workshop first under its title.
fn start_paired_change_first(s: &mut App) {
    paired_change_first(s, Some(PAIRED_NAME));
}

/* ------------------------------------------------------- the computer */

/// The machine ids the pictures give this computer and its two paired ones.
const HERE_BOX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SERVER: (&str, &str) = ("sample-server", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
const SHED: (&str, &str) = ("sample-shed", "cccccccccccccccccccccccccccccccc");
const SERVER_NAME: &str = "ubuntu";
const SERVER_FOLDERS: [&str; 2] = ["/srv/phrasebook", "/srv/website"];

/// One paired computer of a picture.
struct Peer {
    pairing: (&'static str, &'static str),
    name: &'static str,
    ready: bool,
    /// What its list says of phrasebook's folders there.
    state: &'static str,
}

fn server(ready: bool, state: &'static str) -> Peer {
    Peer {
        pairing: SERVER,
        name: SERVER_NAME,
        ready,
        state,
    }
}

/// phrasebook as `peer`'s own list of projects has it.
fn peer_projects(peer: &Peer) -> Value {
    let records: Vec<Value> = SERVER_FOLDERS
        .iter()
        .map(|path| json!({"root": path, "approval": {"state": peer.state}}))
        .collect();
    json!({"result": {"workspaces": [], "projects": [{
        "projectId": "mc",
        "name": "phrasebook",
        "roots": SERVER_FOLDERS,
        "rootRecords": records,
    }]}})
}

/// Pairs this computer, called laptop, with `peers`, each of which the
/// directory says holds phrasebook.
fn pair_all(s: &mut App, peers: &[Peer]) {
    use alfonso_core::wire::projects::{computers::locations, listing};
    name_computer(s, None);
    if let Some(inventory) = s.data.computers.inventory.as_mut() {
        let device = inventory.devices[0].clone();
        inventory.name = Some("laptop".into());
        inventory.devices = peers
            .iter()
            .map(|peer| {
                let mut device = device.clone();
                device.fingerprint = peer.pairing.0.into();
                device.name = Some(peer.name.into());
                device
            })
            .collect();
    }
    let holders: Vec<Value> = peers
        .iter()
        .map(|peer| {
            json!({"machine": peer.pairing.1, "name": peer.name, "rootKeys": ["k"], "unkeyed": false})
        })
        .collect();
    let directory = json!({"result": {
        "generation": 1,
        "thisComputer": HERE_BOX,
        "projects": [{"projectId": "mc", "computers": holders}],
        "workspaces": [],
    }});
    let paired: Vec<_> = peers
        .iter()
        .map(|peer| (peer.pairing.0, peer.pairing.1, peer.ready))
        .collect();
    let listings: Vec<_> = peers
        .iter()
        .filter(|peer| peer.ready)
        .map(|peer| {
            let list = listing(peer_projects(peer).to_string().as_bytes()).expect("a list");
            (peer.pairing.1.to_owned(), list)
        })
        .collect();
    crate::source::project_computers::scene(
        s,
        locations(directory.to_string().as_bytes()).expect("a directory"),
        &paired,
        listings,
    );
}

/// The form for a hire into phrasebook with `here` for its folders on this
/// computer and `peers` paired with it, filled in.
fn on_computers(s: &mut App, here: &[&str], peers: &[Peer]) {
    places(s, "");
    mc_folders(s, here, false);
    pair_all(s, peers);
    crate::dialog::hire::open_project(s, "mc", &mut Tx::default());
    fill_on_its_computer(s, &peers[0]);
}

/// Fills the open form from the computer it is on: the answers of `peer`
/// when it is on a paired one, this computer's samples otherwise.
fn fill_on_its_computer(s: &mut App, peer: &Peer) {
    let window = s.windows.first_id();
    super::elsewhere::maintain(s, window);
    if opened_mut(s, window).is_some_and(|opened| opened.is_paired()) {
        answer_there(s, peer);
    } else {
        answered(s);
        preview(s);
    }
    if let Some(opened) = opened_mut(s, window) {
        picture_avatar(opened);
        opened.purpose = TextEdit::new(PURPOSE);
    }
    super::observe_dispatch(s, window);
}

/// Answers every read the form makes of its paired computer, from the
/// samples recorded over a paired link.
fn answer_there(s: &mut App, peer: &Peer) {
    use crate::source::agent_dialogs::hire::{Answer as Answered, Call, Reply};
    let window = s.windows.first_id();
    for _ in 0..4 {
        let Some(opened) = opened_mut(s, window) else {
            return;
        };
        let calls = opened.paired_calls();
        if calls.is_empty() {
            break;
        }
        for (opening, call) in calls {
            let answer = match call {
                Call::Enumerate => {
                    Answered::Enumerated(Ok(alfonso_core::wire::projects::paired_listing(
                        peer_projects(peer).to_string().as_bytes(),
                    )
                    .expect("a paired list")))
                }
                Call::Personas => Answered::Personas(persona_choices_reply(Ok(reply(
                    "persona-choices-paired-desktop",
                )))),
                Call::Models(harness) => Answered::Models(harness, models()),
                Call::Preview(id) => {
                    let read = alfonso_core::wire::agent_configuration::configuration(&reply(
                        "configuration-preview-paired-desktop",
                    ));
                    Answered::Preview(id, read)
                }
                _ => continue,
            };
            super::answered(s, window, Reply { opening, answer }, &mut Tx::default());
        }
    }
}

/// phrasebook has folders here and on the server: this computer is chosen.
fn computer_choice(s: &mut App) {
    on_computers(s, &DESIGN_FOLDERS, &[server(true, "approved")]);
}

fn computer_choice_menu(s: &mut App) {
    computer_choice(s);
    super::elsewhere::open_menu(s, &mut Tx::default());
}

/// Only the server has a folder: it is said, and there is nothing to pick.
fn computer_only_there(s: &mut App) {
    on_computers(s, &[], &[server(true, "approved")]);
}

/// The server picked over this computer, with its persona and folders.
fn computer_there(s: &mut App) {
    computer_choice(s);
    pick_there(s, &server(true, "approved"));
}

fn pick_there(s: &mut App, peer: &Peer) {
    super::elsewhere::pick_for_picture(s, peer.pairing.0, peer.name);
    fill_on_its_computer(s, peer);
}

/// The server went while the form was on it.
fn computer_lost(s: &mut App) {
    computer_there(s);
    pair_all(s, &[server(false, "approved")]);
    super::elsewhere::maintain(s, s.windows.first_id());
    super::observe_dispatch(s, s.windows.first_id());
}

/// Only the server has the folder, and it isn't connected.
fn computer_away(s: &mut App) {
    on_computers(s, &[], &[server(false, "approved")]);
}

/// The server's folder isn't approved there yet.
fn computer_unapproved(s: &mut App) {
    on_computers(s, &[], &[server(true, "unapproved")]);
}

/// A second paired computer has the folder too, but isn't connected.
fn computer_left_out(s: &mut App) {
    let shed = Peer {
        pairing: SHED,
        name: "shed",
        ready: false,
        state: "approved",
    };
    on_computers(s, &DESIGN_FOLDERS, &[server(true, "approved"), shed]);
}

/// A computer whose name runs longer than any row.
fn computer_long(s: &mut App) {
    let long = Peer {
        name: "the-build-server-in-the-back-of-the-garage-beside-the-weather-station-and-the-old-cameras",
        ..server(true, "approved")
    };
    on_computers(s, &DESIGN_FOLDERS, std::slice::from_ref(&long));
    pick_there(s, &long);
}

/// Two paired computers with the name `name`, by ids as the account has them.
fn namesakes(name: &'static str) -> [Peer; 2] {
    [
        (
            "9f72ea0cf49536e3c66c787f705186df",
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        ),
        (
            "84126d0dd850199be29021aadbaee68c",
            "cccccccccccccccccccccccccccccccc",
        ),
    ]
    .map(|pairing| Peer {
        pairing,
        name,
        ..server(true, "approved")
    })
}

/// The choice between two paired computers of one name, with one of them
/// picked, or with the `menu` that tells them apart.
fn computer_namesakes(s: &mut App, menu: bool) {
    let peers = namesakes("MacBook Pro");
    on_computers(s, &DESIGN_FOLDERS, &peers);
    pick_there(s, &peers[0]);
    if menu {
        super::elsewhere::open_menu(s, &mut Tx::default());
    }
}

/// The same with a name too long for the row, which keeps the id in sight.
fn computer_namesake_long(s: &mut App) {
    let peers = namesakes(
        "MacBook Pro on the long table by the window of the northern reading room, second from the door",
    );
    on_computers(s, &DESIGN_FOLDERS, &peers);
    pick_there(s, &peers[0]);
}

/// The steps while the server makes the hire.
fn computer_making(s: &mut App) {
    computer_there(s);
    making_there(s, None);
}

/// No answer came, and the folder can't be used there any more.
fn computer_no_answer(s: &mut App) {
    computer_there(s);
    making_there(s, Some("This folder isn't available on ubuntu."));
}

fn making_there(s: &mut App, why: Option<&str>) {
    let window = s.windows.first_id();
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Some((_, request, name)) =
        opened
            .form
            .request(&opened.purpose.text, &opened.name.text, || "picture".into())
    else {
        return;
    };
    let head = opened
        .form
        .place
        .head
        .as_ref()
        .map(|head| head.name.clone());
    let mut making = Making::new(name, request.clone(), head).on(Some(SERVER_NAME));
    if why.is_some() {
        making.finish(
            &request,
            Err(alfonso_core::wire::agent_details::Failure::Unanswered),
        );
    }
    opened.page = Page::Making(Box::new(making));
    if let Some(dispatch) = &mut opened.dispatch {
        dispatch.retry_note = why.map(str::to_owned);
    }
    super::observe_dispatch(s, window);
}

#[cfg(tests_in = "dialogs")]
#[cfg(test)]
mod tests {
    use rune::Runtime;

    use super::*;
    use crate::screen_tests::{rect_of, window_of};

    /// A computer name longer than any subtitle has room for.
    const LONG_NAME: &str = "Workshop computer in the back of the garage beside the weather \
         station and the shelves of old film cameras that nobody has used in years";

    const CARD_LINE: &str = "Approval \u{b7} 2m ago";
    const FORM_LINE: &str = "Into phrasebook \u{b7} reports to Mae";

    /// What one drawn text says and where: its words, its rectangle, and
    /// whether it was cut short or wraps.
    struct Drawn {
        text: String,
        rect: [f32; 4],
        cut: bool,
        wraps: bool,
    }

    fn drawn(rt: &Runtime<App>, matches: impl Fn(&str) -> bool) -> Option<Drawn> {
        let mut found: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|element| !element.exiting && element.text.as_deref().is_some_and(&matches))
            .map(|element| Drawn {
                text: element.text.unwrap_or_default(),
                rect: element.rect,
                cut: element.text_cut,
                wraps: element.wrap,
            })
            .collect();
        assert!(found.len() <= 1, "one text matches, not {}", found.len());
        found.pop()
    }

    /// The line under the dialog's title that ends with `rest`.
    fn subtitle(rt: &Runtime<App>, rest: &str) -> Option<Drawn> {
        drawn(rt, |text| text.ends_with(rest))
    }

    /// Draws frames until `done`, failing after two seconds of them.
    fn until(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
        for _ in 0..120 {
            if done(rt) {
                return;
            }
            rt.frame(1. / 60.);
        }
        panic!("timed out waiting for {what}");
    }

    fn shown(rt: &mut Runtime<App>, line: &str) -> Drawn {
        until(rt, line, |rt| subtitle(rt, line).is_some());
        subtitle(rt, line).unwrap()
    }

    fn enabled(rt: &Runtime<App>, key: &str) -> bool {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .is_some_and(|element| element.focusable && !element.disabled)
    }

    fn window_with(size: (f32, f32), scene: impl FnOnce(&mut App)) -> Runtime<App> {
        let mut rt = window_of(size);
        rt.update(|s, _| scene(s));
        rt
    }

    const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

    #[test]
    fn paired_card_decline_and_form_name_the_filing_computer_first() {
        for size in SIZES {
            let mut rt = window_with(size, start_paired_proposal);
            let line = shown(&mut rt, CARD_LINE);
            assert_eq!(
                line.text,
                format!("Workshop \u{b7} {CARD_LINE}"),
                "{size:?}"
            );
            assert!(!line.cut, "{size:?}: the short name is whole");
            rt.update(|s, _| {
                crate::panes::ask_dialog::proposal::scene_replying(s, &sampled_reply());
            });
            until(&mut rt, "the reply field", |rt| {
                rect_of(rt, crate::panes::ask_dialog::proposal::REPLY).is_some()
            });
            assert_eq!(
                subtitle(&rt, CARD_LINE).unwrap().text,
                format!("Workshop \u{b7} {CARD_LINE}"),
                "{size:?}: declining keeps the computer's name"
            );

            let mut rt = window_with(size, start_paired_change_first);
            let line = shown(&mut rt, FORM_LINE);
            assert_eq!(
                line.text,
                format!("Workshop \u{b7} {FORM_LINE}"),
                "{size:?}"
            );
            assert!(!line.cut, "{size:?}: the short name is whole");
        }
    }

    #[test]
    fn proposals_made_here_keep_their_line() {
        let mut rt = window_with((1280., 800.), start_proposal);
        assert_eq!(shown(&mut rt, CARD_LINE).text, CARD_LINE);
        let mut rt = window_with((1280., 800.), start_change_first);
        assert_eq!(shown(&mut rt, FORM_LINE).text, FORM_LINE);
    }

    #[test]
    fn a_long_computer_name_gives_way_at_the_end_and_reads_whole() {
        let start: String = LONG_NAME.chars().take(12).collect();
        let room =
            crate::dialog::line_width(&format!("{start}\u{2026}"), 12., 16., crate::ui::REGULAR);
        let card = |s: &mut App| paired_proposal(s, Some(LONG_NAME));
        let form = |s: &mut App| paired_change_first(s, Some(LONG_NAME));
        for size in [(980., 640.), (1728., 1080.)] {
            for (mut rt, line, controls) in [
                (
                    window_with(size, card),
                    CARD_LINE,
                    &[
                        crate::panes::ask_dialog::proposal::DECLINE,
                        crate::panes::ask_dialog::proposal::CHANGE,
                        crate::panes::ask_dialog::proposal::HIRE,
                    ][..],
                ),
                (
                    window_with(size, form),
                    FORM_LINE,
                    &[super::super::CANCEL, super::super::HIRE][..],
                ),
            ] {
                let drawn = shown(&mut rt, line);
                assert_eq!(
                    drawn.text,
                    format!("{LONG_NAME} \u{b7} {line}"),
                    "{size:?}: a screen reader reads the whole line"
                );
                assert!(drawn.cut, "{size:?}: the long line is cut at its end");
                assert!(
                    drawn.rect[2] >= room,
                    "{size:?}: room for {start:?} and the ellipsis ({room}), not {}",
                    drawn.rect[2]
                );
                let close = rect_of(&rt, crate::dialog::CLOSE_BUTTON).expect("Close");
                assert!(
                    drawn.rect[0] + drawn.rect[2] <= close[0],
                    "{size:?}: the line stops before Close"
                );
                for key in controls
                    .iter()
                    .copied()
                    .chain([crate::dialog::CLOSE_BUTTON])
                {
                    let [x, y, w, h] = rect_of(&rt, key).unwrap_or_else(|| panic!("{key}"));
                    assert!(
                        x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
                        "{size:?}: {key} is in the window"
                    );
                    assert!(enabled(&rt, key), "{size:?}: {key} can be pressed");
                }
            }
        }
    }

    #[test]
    fn warnings_naming_a_long_computer_wrap_whole() {
        use crate::source::agent_dialogs::hire::Answer as Answered;
        for size in [(980., 640.), (1728., 1080.)] {
            let mut rt = window_with(size, |s| {
                paired_proposal(s, Some(LONG_NAME));
                // The paired computer lists no project by the proposal's id.
                let none =
                    alfonso_core::wire::projects::paired_listing(br#"{"result":{"projects":[]}}"#)
                        .unwrap();
                crate::panes::ask_dialog::proposal::scene_paired_reads(
                    s,
                    vec![Answered::Enumerated(Ok(none))],
                );
            });
            let warning = format!("This project isn't available on {LONG_NAME}.");
            until(&mut rt, "the warning", |rt| {
                drawn(rt, |text| text == warning).is_some()
            });
            let drawn_warning = drawn(&rt, |text| text == warning).unwrap();
            assert!(
                drawn_warning.wraps && !drawn_warning.cut,
                "{size:?}: the warning wraps whole"
            );

            let mut rt = window_with(size, |s| paired_change_first(s, Some(LONG_NAME)));
            shown(&mut rt, FORM_LINE);
            rt.update(|s, _| {
                s.data.computer_bindings.resolve([]);
            });
            until(&mut rt, "the stale form", |rt| {
                rect_of(rt, "hire-stale").is_some()
            });
            let stale = drawn(&rt, |text| text == super::super::REOPEN).expect("the warning");
            assert!(
                stale.wraps && !stale.cut,
                "{size:?}: the warning wraps whole"
            );
            assert_eq!(
                subtitle(&rt, FORM_LINE).unwrap().text,
                format!("{LONG_NAME} \u{b7} {FORM_LINE}"),
                "{size:?}: the disconnected form keeps the name"
            );
        }
    }

    #[test]
    fn only_the_changed_forms_hire_waits_for_the_computers_name() {
        let mut rt = window_with((1280., 800.), |s| paired_proposal(s, None));
        assert_eq!(
            shown(&mut rt, CARD_LINE).text,
            format!("Paired computer \u{b7} {CARD_LINE}")
        );
        for key in [
            crate::panes::ask_dialog::proposal::DECLINE,
            crate::panes::ask_dialog::proposal::CHANGE,
            crate::panes::ask_dialog::proposal::HIRE,
        ] {
            assert!(enabled(&rt, key), "the card's {key} needs no name");
        }

        let mut rt = window_with((1280., 800.), |s| paired_change_first(s, None));
        assert_eq!(
            shown(&mut rt, FORM_LINE).text,
            format!("Paired computer \u{b7} {FORM_LINE}")
        );
        assert!(
            rect_of(&rt, super::super::HIRE).is_some() && !enabled(&rt, super::super::HIRE),
            "Hire waits until the computer is named"
        );
        rt.update(|s, _| name_computer(s, Some(PAIRED_NAME)));
        let named = format!("Workshop \u{b7} {FORM_LINE}");
        until(&mut rt, "the named form", |rt| {
            subtitle(rt, FORM_LINE).is_some_and(|line| line.text == named)
        });
        until(&mut rt, "Hire", |rt| enabled(rt, super::super::HIRE));
    }

    #[test]
    fn a_card_keeps_naming_its_computer_once_the_list_loses_the_name() {
        let mut rt = window_with((1280., 800.), start_paired_proposal);
        let named = format!("Workshop \u{b7} {CARD_LINE}");
        assert_eq!(shown(&mut rt, CARD_LINE).text, named);
        rt.update(|s, _| {
            s.data.computers.inventory = None;
            crate::panes::ask_dialog::proposal::scene_replying(s, &sampled_reply());
        });
        until(&mut rt, "the reply field", |rt| {
            rect_of(rt, crate::panes::ask_dialog::proposal::REPLY).is_some()
        });
        rt.update(|s, _| assert!(s.data.computer_label(PAIRED).is_none()));
        assert_eq!(subtitle(&rt, CARD_LINE).unwrap().text, named);
    }

    #[test]
    fn a_card_keeps_the_filing_name_even_if_the_list_changes_before_its_first_frame() {
        let mut rt = window_with((1280., 800.), |s| {
            start_paired_proposal(s);
            s.data.computers.inventory = None;
        });
        assert_eq!(
            shown(&mut rt, CARD_LINE).text,
            format!("Workshop · {CARD_LINE}")
        );
    }

    #[test]
    fn a_device_id_in_place_of_a_name_cannot_enable_the_changed_hire() {
        let mut rt = window_with((1280., 800.), |s| paired_change_first(s, Some(PAIRED)));
        assert_eq!(
            shown(&mut rt, FORM_LINE).text,
            format!("Paired computer · {FORM_LINE}")
        );
        assert!(rect_of(&rt, super::super::HIRE).is_some());
        assert!(!enabled(&rt, super::super::HIRE));
        rt.update(|s, _| name_computer(s, Some(PAIRED_NAME)));
        until(&mut rt, "the named form", |rt| {
            subtitle(rt, FORM_LINE)
                .is_some_and(|line| line.text == format!("Workshop · {FORM_LINE}"))
                && enabled(rt, super::super::HIRE)
        });
    }

    #[test]
    fn a_fingerprint_is_never_shown_as_the_computers_name() {
        let mut rt = window_with((1280., 800.), |s| paired_proposal(s, Some(PAIRED)));
        assert_eq!(
            shown(&mut rt, CARD_LINE).text,
            format!("Paired computer \u{b7} {CARD_LINE}")
        );
    }
}
