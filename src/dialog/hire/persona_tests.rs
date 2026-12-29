//! A head's proposal with a persona from the Catalog or one it wrote, and
//! the hire form's Made of row, driven through a window with recorded
//! replies from Prefrontal's samples: what each press sends, exactly, and
//! that nothing goes without one.

use alfonso_core::gate::Gate;
use alfonso_core::panes::hire::{MadeOf, PROPOSED_CATALOG, picks};
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::NOT_INSTALLED;
use rune::{KeyEvent, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::scenes::sample;
use super::tests::{Calls, form_ready, press, sent, until, until_drawn};
use super::*;
use crate::panes::ask_dialog::proposal as card;
use crate::screen_tests::{rect_of, settle, window_of};

fn persona_sample(name: &str) -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../fixtures/hire-persona-v1.10/samples.json"
    ))
    .unwrap();
    samples[name].clone()
}

/// Prefrontal's and routing's recorded answers. An answer to a proposal is
/// the sampled approval, or none at all for `lost`; a persona's read is the
/// sampled defaults, or for a Catalog package the refusal Prefrontal gives
/// until it is installed.
fn replies(calls: &Calls, lost: bool, op: Op, params: Value) -> Result<Vec<u8>, CallError> {
    calls.borrow_mut().push((op, params.clone()));
    let reply = match op {
        Op::CoreAgentPersonaChoices => sample("persona-choices-before-hire")["reply"].clone(),
        Op::RoutingHeadChoices => json!({"result": {
            "catalog_version": "1",
            "runner_module": params["runner_module"],
            "models": [
                {"provider": "anthropic", "model": "claude-opus-4-7", "service_tiers": ["standard"]},
            ],
        }}),
        Op::CoreAgentConfiguration => {
            // The proposed persona isn't installed; the listed ones are.
            if params["personaId"] == "@cortexkit/hire-persona" {
                let refusal =
                    super::tests::configuration_sample("catalog_persona_not_found")["reply"]
                        .clone();
                return Err(CallError::Module(serde_json::from_value(refusal).unwrap()));
            }
            let mut reply = super::tests::configuration_sample("persona_defaults")["reply"].clone();
            reply["result"]["persona"]["id"] = params["personaId"].clone();
            reply
        }
        Op::CoreAskAnswer if lost => {
            return Err(CallError::OutcomeUnknown(
                std::io::Error::other("no answer came").into(),
            ));
        }
        Op::CoreAskAnswer => persona_sample("catalog-approve-with-picks")["reply"].clone(),
        Op::CoreAskGet => sample("ask-answered-hire-started")["reply"].clone(),
        Op::CoreAgentHire => sample("hire-supervised-resumed")["reply"].clone(),
        other => panic!("unexpected call: {}", other.name()),
    };
    Ok(reply.to_string().into_bytes())
}

fn window(lost: bool) -> (Runtime<App>, Calls) {
    let mut rt = window_of((1400., 1200.));
    let calls = Calls::default();
    let seen = calls.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.agent_dialogs.calls =
            Some(Box::new(move |op, params| replies(&seen, lost, op, params)));
    });
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    (rt, calls)
}

/// The proposal a sampled list of open asks carries, filed by an Alfonso
/// of the window's fleet and open in the ask's dialog.
fn open(rt: &mut Runtime<App>, name: &str) -> String {
    // The registry lists the project the proposals hire into, with the
    // folder they froze, as the hire form needs before it hires.
    super::start_tests::list_reef(rt, &["/work/hire-persona/project"]);
    let list = serde_json::to_vec(&persona_sample(name)["reply"]).unwrap();
    let id = super::tests::open_listed(rt, &list, 0);
    assert!(rect_of(rt, card::HIRE).is_some(), "the card is open");
    id
}

fn drawn(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn pick(rt: &mut Runtime<App>, list: &str, option: &str) {
    press(rt, &card::pick_key(list, option));
}

/// The hire form, once what it hires with and the model are read.
fn form_holds_a_persona(s: &App) -> bool {
    opened(s, crate::state::FIRST).is_some_and(|opened| {
        (opened.form.persona().is_some() || opened.form.proposal_persona().is_some())
            && opened.form.model().is_some()
    })
}

/// Hire on a Catalog persona's card sends nothing until each list has its
/// picks, then the approval with exactly the picks shown, once.
#[test]
fn a_catalog_hire_card_sends_its_picks_with_one_press_once_each_list_has_them() {
    let (mut rt, calls) = window(false);
    let id = open(&mut rt, "catalog-card-with-picks");
    assert!(drawn(&rt, "hire-persona 1.0.0 from @cortexkit"));
    assert!(drawn(&rt, card_from_catalog()));
    assert!(drawn(&rt, picks::WAITING));
    press(&mut rt, card::HIRE);
    assert!(
        sent(&calls, Op::CoreAskAnswer).is_empty(),
        "a list still waits"
    );
    pick(&mut rt, "calendar", "cal-personal");
    pick(&mut rt, "calendar", "also-bound");
    pick(&mut rt, "digest", "room-updates");
    assert!(drawn(&rt, picks::READY));
    assert!(
        sent(&calls, Op::CoreAskAnswer).is_empty(),
        "picking sends nothing"
    );
    press(&mut rt, card::HIRE);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 1);
    let mut expected = persona_sample("catalog-approve-with-picks")["request"]["params"].clone();
    expected["requestID"] = json!(id);
    expected["answeredAt"] = answers[0]["answeredAt"].clone();
    expected["expectedRevision"] = json!(1);
    assert!(answers[0]["answeredAt"].is_i64());
    assert_eq!(answers[0], expected);
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(
        sent(&calls, Op::CoreAskAnswer).len(),
        1,
        "nothing goes again"
    );
}

fn card_from_catalog() -> &'static str {
    alfonso_core::panes::hire::proposal::FROM_CATALOG
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Tab reaches every option in the card's order, and Return picks the one
/// that holds the keyboard.
#[test]
fn the_catalog_cards_options_take_the_keyboard_in_the_cards_order() {
    let (mut rt, calls) = window(false);
    open(&mut rt, "catalog-card-with-picks");
    let order: Vec<String> = [
        ("calendar", "also-bound"),
        ("calendar", "cal-personal"),
        ("calendar", "cal-shared"),
        ("digest", "room-planning"),
        ("digest", "room-updates"),
    ]
    .iter()
    .map(|(list, option)| card::pick_key(list, option))
    .collect();
    let mut reached = Vec::new();
    for _ in 0..40 {
        rt.key(KeyEvent::from(rune::Key::Tab));
        settle(&mut rt, 2);
        if let Some(key) = focused(&rt).filter(|key| order.contains(key))
            && !reached.contains(&key)
        {
            reached.push(key);
        }
    }
    assert_eq!(reached, order);
    for key in [&order[1], &order[4], &order[0]] {
        for _ in 0..40 {
            if focused(&rt).as_ref() == Some(key) {
                break;
            }
            rt.key(KeyEvent::from(rune::Key::Tab));
            settle(&mut rt, 2);
        }
        rt.key(KeyEvent::from(rune::Key::Enter));
        settle(&mut rt, 3);
    }
    assert!(drawn(&rt, picks::READY));
    press(&mut rt, card::HIRE);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(
        answers[0]["selections"],
        json!({"calendar": ["cal-personal", "also-bound"], "digest": ["room-updates"]})
    );
}

/// An approval that got no answer goes again only on Try again, with the
/// very picks it carried, even if the card could show others.
#[test]
fn a_lost_catalog_approval_goes_again_with_the_same_picks() {
    let (mut rt, calls) = window(true);
    open(&mut rt, "catalog-card-with-picks");
    pick(&mut rt, "calendar", "cal-shared");
    pick(&mut rt, "digest", "room-planning");
    press(&mut rt, card::HIRE);
    until_drawn(&mut rt, "Try again", |rt| {
        rect_of(rt, card::RETRY).is_some()
    });
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(
        sent(&calls, Op::CoreAskAnswer).len(),
        1,
        "no resend by itself"
    );
    press(&mut rt, card::RETRY);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0], answers[1]);
    assert_eq!(
        answers[1]["selections"],
        json!({"calendar": ["cal-shared"], "digest": ["room-planning"]})
    );
}

/// A written persona's card says who wrote it and what it changed, its
/// Read… opens its text under the row, and the Changes row's Change… opens
/// the form, whose Hire sends the persona exactly as proposed.
#[test]
fn a_written_persona_hires_from_the_form_exactly_as_proposed() {
    let (mut rt, calls) = window(false);
    let id = open(&mut rt, "desktop-pending-compose");
    assert!(drawn(&rt, "New: Issue Triage"));
    assert!(drawn(&rt, "code.read/v1 off"));
    assert!(rect_of(&rt, "ask-document").is_none());
    press(&mut rt, card::READ);
    until_drawn(&mut rt, "the persona's text", |rt| {
        rect_of(rt, "ask-document").is_some()
    });
    press(&mut rt, card::READ);
    until_drawn(&mut rt, "the text closed", |rt| {
        rect_of(rt, "ask-document").is_none()
    });
    press(&mut rt, card::CHANGES);
    until(
        &mut rt,
        "the form, filled from the proposal",
        form_holds_a_persona,
    );
    assert!(drawn(&rt, "New: Issue Triage"));
    assert!(drawn(&rt, alfonso_core::panes::hire::COMPOSED_NOT_YET));
    assert!(
        sent(&calls, Op::CoreAgentConfiguration).is_empty(),
        "a written persona has no id to read by"
    );
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    let decision = &persona_sample("desktop-pending-compose")["reply"]["result"][0]["hireDecision"];
    for field in [
        "name",
        "tag",
        "persona",
        "persona_digest",
        "configuration",
        "purpose",
        "harness",
        "model",
        "placement",
        "start_folder",
    ] {
        assert_eq!(hires[0][field], decision[field], "{field}");
    }
    assert_eq!(hires[0]["proposal"], json!(id));
    assert!(sent(&calls, Op::CoreAskAnswer).is_empty());
}

/// Change first on a Catalog persona's card shows its picks, says why Hire
/// waits and sends nothing; a built-in persona picked instead hires with
/// none of the proposal's persona.
#[test]
fn change_first_on_a_catalog_persona_holds_hire_until_another_is_picked() {
    let (mut rt, calls) = window(false);
    let id = open(&mut rt, "catalog-card-with-picks");
    pick(&mut rt, "calendar", "cal-personal");
    pick(&mut rt, "digest", "room-updates");
    press(&mut rt, card::CHANGE);
    until(
        &mut rt,
        "the form, filled from the proposal",
        form_holds_a_persona,
    );
    until_drawn(&mut rt, "why nothing shows of the persona", |rt| {
        drawn(rt, NOT_INSTALLED)
    });
    assert_eq!(
        sent(&calls, Op::CoreAgentConfiguration),
        [json!({"personaId": "@cortexkit/hire-persona"})]
    );
    assert!(drawn(
        &rt,
        "Calendars this pack may read: Personal (iCloud)"
    ));
    assert!(drawn(&rt, "Room for the daily digest: Updates"));
    assert!(drawn(&rt, PROPOSED_CATALOG));
    press(&mut rt, HIRE);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty(), "Hire waits");
    press(&mut rt, PERSONA);
    assert!(rect_of(&rt, PROPOSAL_PERSONA).is_some());
    press(&mut rt, &persona_key(0));
    until(&mut rt, "the listed persona picked", |s| {
        opened(s, crate::state::FIRST).is_some_and(|opened| {
            matches!(opened.page, Page::Form) && opened.form.persona().is_some()
        })
    });
    assert!(!drawn(&rt, PROPOSED_CATALOG));
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(
        hires[0]["persona"],
        json!({"package": "@cortexkit/persona-swe-head"})
    );
    assert_eq!(hires[0]["proposal"], json!(id));
    assert!(hires[0].get("configuration").is_none());
    assert!(hires[0].get("persona_digest").is_none());
}

/// A Catalog persona's Read… opens the Catalog on its package, with the
/// dialogs closed first.
#[test]
fn read_on_a_catalog_persona_opens_it_in_the_catalog() {
    let (mut rt, calls) = window(false);
    open(&mut rt, "catalog-card-with-picks");
    press(&mut rt, card::READ);
    settle(&mut rt, 4);
    let window = rt.state.windows.first();
    assert!(window.dialog.is_none());
    assert_eq!(
        window.panes.catalog.pick,
        Some(alfonso_core::panes::catalog::Pick::Package(
            "@cortexkit/hire-persona".into()
        ))
    );
    assert!(sent(&calls, Op::CoreAskAnswer).is_empty());
}

/// The form reads what its persona is made of once, as the samples record
/// the read, and See… shows it on the configuration page with nothing to
/// change; Back returns to the form.
#[test]
fn the_hire_forms_made_of_row_reads_once_and_see_shows_it_to_read() {
    let (mut rt, calls) = window(false);
    rt.update(|s, tx| {
        let place = alfonso_core::panes::hire::Place::project(
            "project-reef",
            "reef",
            None,
            alfonso_core::panes::hire::Folders::one("/work/hire-app/project"),
        );
        let opened = Opened::new(s, place, 0, None);
        show(s, opened, tx);
    });
    settle(&mut rt, 4);
    until(
        &mut rt,
        "the form's personas and models are read",
        form_ready,
    );
    until(&mut rt, "what the persona is made of is read", |s| {
        opened(s, crate::state::FIRST)
            .is_some_and(|opened| matches!(opened.form.made_of(), MadeOf::Read(_)))
    });
    let reads = sent(&calls, Op::CoreAgentConfiguration);
    assert_eq!(reads, [json!({"personaId": "@cortexkit/persona-swe-head"})]);
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(
        sent(&calls, Op::CoreAgentConfiguration).len(),
        1,
        "read once"
    );
    press(&mut rt, SEE);
    until_drawn(&mut rt, "the configuration page", |rt| {
        rect_of(rt, crate::dialog::persona_config::BACK).is_some()
    });
    assert!(rect_of(&rt, crate::dialog::persona_config::SAVE).is_none());
    assert!(rect_of(&rt, crate::dialog::persona_config::DEFAULTS).is_none());
    press(&mut rt, crate::dialog::persona_config::BACK);
    until(&mut rt, "the form again", |s| {
        opened(s, crate::state::FIRST).is_some()
    });
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

#[test]
fn a_catalog_workspace_head_refusal_explains_the_placement_and_keeps_every_choice() {
    check_workspace_refusal(
        "placement_not_allowed",
        Some(
            "A catalog persona needs a project. Hire it into a project, or give the workspace head a built-in or local persona.",
        ),
        "This version of Agent Coordination can’t hire a workspace head from the Catalog.",
    );
}

#[test]
fn the_same_role_and_code_do_not_imply_a_catalog_restriction() {
    for detail in [None, Some("Internal service details")] {
        check_workspace_refusal(
            "placement_not_allowed",
            detail,
            "Agent Coordination doesn’t allow this hire in the selected role.",
        );
    }
    check_workspace_refusal(
        "workspace_head_persona_not_installed",
        None,
        "Install this persona from the Catalog before hiring a workspace head.",
    );
}

fn check_workspace_refusal(code: &'static str, detail: Option<&'static str>, words: &str) {
    let (mut rt, calls) = window(false);
    let listed = crate::dialog::agent_scenes::value(super::scenes::LISTED_PERSONAS);
    let (at, row) = listed["reply"]["result"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .find(|(_, row)| row["source"]["package"].is_string())
        .unwrap();
    let package = row["source"]["package"].clone();
    let seen = calls.clone();
    rt.update(move |s, tx| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| match op {
            Op::CoreAgentPersonaChoices => Ok(listed["reply"].to_string().into_bytes()),
            Op::CoreAgentHire => {
                seen.borrow_mut().push((op, params));
                // Older servers refused even an installed Catalog persona
                // before creating a workspace head. This is a result, not
                // a call error. Its detail is not meant for display.
                let mut result = json!({"state": "refused", "code": code});
                if let Some(detail) = detail {
                    result["detail"] = json!(detail);
                }
                Ok(json!({"result": result}).to_string().into_bytes())
            }
            _ => replies(&seen, false, op, params),
        }));
        let place = Place::cto("workspace-ocean", "Ocean Lab", Some("/work".into()));
        let at = rules::HARNESSES
            .iter()
            .position(|v| *v == alfonso_core::wire::harness_switch::MODEL_RUNNER)
            .unwrap();
        let mut opened = Opened::new(s, place, at, None);
        opened.name = TextEdit::new("Juniper");
        opened.purpose = TextEdit::new("Coordinate releases.");
        show(s, opened, tx);
    });
    until(&mut rt, "the workspace head form", form_ready);
    press(&mut rt, PERSONA);
    press(&mut rt, &persona_key(at));
    until_drawn(&mut rt, "the workspace head Hire button", |rt| {
        rect_of(rt, HIRE).is_some()
    });
    let before = opened(&rt.state, crate::state::FIRST).unwrap();
    let avatar = before.form.avatar().cloned();
    let model = before.form.model();
    assert!(avatar.is_some() && model.is_some());
    press(&mut rt, HIRE);
    until(&mut rt, "the refusal", |s| {
        opened(s, crate::state::FIRST).is_some_and(|o| o.form.refused().is_some())
    });
    let after = opened(&rt.state, crate::state::FIRST).unwrap();
    assert!(matches!(after.page, Page::Form));
    assert_eq!(after.name.text, "Juniper");
    assert_eq!(after.purpose.text, "Coordinate releases.");
    assert_eq!(after.form.model(), model);
    assert_eq!(after.form.avatar(), avatar.as_ref());
    assert_eq!(after.form.preview_of().as_deref(), package.as_str());
    let sent = sent(&calls, Op::CoreAgentHire);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0]["placement"],
        json!({"role":"workspace_head","workspace_id":"workspace-ocean"})
    );
    assert_eq!(sent[0]["persona"], json!({"package":package}));
    assert_eq!(after.form.refused(), Some(words));
    until_drawn(&mut rt, "the placement explanation", |rt| drawn(rt, words));
    if let Some(detail) = detail {
        assert!(!drawn(&rt, detail));
    }
}

#[test]
fn the_hire_form_reads_the_listed_catalog_package_and_shows_its_install_refusal() {
    let (mut rt, calls) = window(false);
    let sample = persona_sample("catalog-app-already");
    let params = &sample["request"]["params"];
    let refusal = persona_sample("catalog-approve-picks-required")["reply"].clone();
    let mut listed = crate::dialog::agent_scenes::value(super::scenes::LISTED_PERSONAS);
    let rows = listed["reply"]["result"]["choices"].as_array_mut().unwrap();
    let (at, row) = rows
        .iter_mut()
        .enumerate()
        .find(|(_, row)| row["source"]["package"].is_string())
        .unwrap();
    let package = row["source"]["package"].clone();
    // Keep the ID distinct so that the preview has to use the package name.
    row["id"] = params["name"].clone();
    let seen = calls.clone();
    let name = params["name"].as_str().unwrap().to_owned();
    let purpose = params["purpose"].as_str().unwrap().to_owned();
    let placement = Placement::read(&params["placement"]).unwrap();
    rt.update(move |s, tx| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| match op {
            Op::CoreAgentPersonaChoices => Ok(listed["reply"].to_string().into_bytes()),
            Op::CoreAgentHire => {
                seen.borrow_mut().push((op, params));
                Err(CallError::Module(
                    serde_json::from_value(refusal.clone()).unwrap(),
                ))
            }
            _ => replies(&seen, false, op, params),
        }));
        let place = alfonso_core::panes::hire::Place {
            placement,
            name: "Reef".into(),
            head: None,
            folder: None,
            folders: alfonso_core::panes::hire::Folders::one("/work/hire-app/project"),
        };
        let mut opened = Opened::new(s, place, 0, None);
        opened.name = TextEdit::new(name);
        opened.purpose = TextEdit::new(purpose);
        show(s, opened, tx);
    });
    until(
        &mut rt,
        "the form's personas and models are read",
        form_ready,
    );
    press(&mut rt, PERSONA);
    press(&mut rt, &persona_key(at));
    until_drawn(&mut rt, "the picked persona's preview is requested", |_| {
        sent(&calls, Op::CoreAgentConfiguration).len() == 2
    });
    assert_eq!(
        sent(&calls, Op::CoreAgentConfiguration).last(),
        Some(&json!({"personaId": package}))
    );
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    press(&mut rt, HIRE);
    until(&mut rt, "the refused hire has returned to the form", |s| {
        opened(s, crate::state::FIRST).is_some_and(|opened| {
            matches!(opened.page, Page::Form) && opened.form.refused().is_some()
        })
    });
    let words = "This persona asks you to choose options when it's installed. Install it from the Catalog first, then hire it.";
    assert!(
        drawn(&rt, words),
        "the form explains which install to do first"
    );
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["persona"], json!({"package": package}));
}

/// See… pressed while Name holds the keyboard opens the configuration page
/// over the form. As the keyboard leaves Name for the page, Rune asks the
/// field's edit handler for its editor once more, with the form already
/// covered; the app goes on, and what was typed is in the form when the
/// page closes. A click on See… in a test first takes the keyboard off
/// Name, while the form is still on top; in the app the press can reach
/// the form while the keyboard still sits in its field, as the crash this
/// guards against shows, so the test presses See… through its action.
#[test]
fn see_pressed_while_typing_a_name_keeps_the_app_and_the_name() {
    let (mut rt, _calls) = window(false);
    rt.update(|s, tx| {
        let place = alfonso_core::panes::hire::Place::project(
            "project-reef",
            "reef",
            None,
            alfonso_core::panes::hire::Folders::one("/work/hire-app/project"),
        );
        let opened = Opened::new(s, place, 0, None);
        show(s, opened, tx);
    });
    settle(&mut rt, 4);
    until(&mut rt, "what the persona is made of is read", |s| {
        opened(s, crate::state::FIRST)
            .is_some_and(|opened| matches!(opened.form.made_of(), MadeOf::Read(_)))
    });
    rt.key(KeyEvent::from(rune::Key::Text(
        "Look after the reef.".into(),
    )));
    press(&mut rt, NAME);
    rt.key(KeyEvent::from(rune::Key::Text("Rowan".into())));
    settle(&mut rt, 3);
    let typed = opened(&rt.state, crate::state::FIRST)
        .unwrap()
        .name
        .text
        .clone();
    assert!(typed.ends_with("Rowan"), "typed into Name: {typed}");
    assert_eq!(
        focused(&rt).as_deref(),
        Some(NAME),
        "Name holds the keyboard"
    );
    rt.update(see_made_of);
    until_drawn(&mut rt, "the configuration page", |rt| {
        rect_of(rt, crate::dialog::persona_config::BACK).is_some()
    });
    assert_ne!(
        focused(&rt).as_deref(),
        Some(NAME),
        "the keyboard left Name for the page"
    );
    press(&mut rt, crate::dialog::persona_config::BACK);
    until(&mut rt, "the form again", |s| {
        opened(s, crate::state::FIRST).is_some()
    });
    let form = opened(&rt.state, crate::state::FIRST).unwrap();
    assert_eq!(form.name.text, typed);
    assert_eq!(form.purpose.text, "Look after the reef.");
}

/// A digest as the private personas of these tests have one.
fn digest(mark: &str) -> String {
    mark.repeat(32)
}

/// Opens the form on a new hire into the reef project over `choices`, which
/// Prefrontal's list of personas answers with whatever it holds then, and
/// with `versions` as this computer's list of private personas.
fn form_over(
    choices: &std::rc::Rc<std::cell::RefCell<Value>>,
    versions: alfonso_core::wire::persona_authoring::private::PersonaList,
) -> (Runtime<App>, Calls) {
    let (mut rt, calls) = window(false);
    let (seen, choices) = (calls.clone(), choices.clone());
    rt.update(move |s, _| {
        crate::source::persona_list::scene(s, versions);
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let slot = params["personaId"].as_str().and_then(SlotReference::parse);
            match (op, slot) {
                (Op::CoreAgentPersonaChoices, _) => {
                    seen.borrow_mut().push((op, params));
                    Ok(choices.borrow().to_string().into_bytes())
                }
                // What a private persona is made of, by its exact version.
                (Op::CoreAgentConfiguration, Some(slot)) => {
                    let mut reply =
                        super::tests::configuration_sample("persona_defaults")["reply"].clone();
                    reply["result"]["persona"] =
                        json!({"id": slot.slug.local_name(), "version": slot.digest.as_str()});
                    seen.borrow_mut().push((op, params));
                    Ok(reply.to_string().into_bytes())
                }
                _ => replies(&seen, false, op, params),
            }
        }));
    });
    super::tests::fill(&mut rt, super::tests::reef(), "notes", || "notes".into());
    (rt, calls)
}

/// Prefrontal's recorded list with a private persona, with every version of
/// it in `marks` in place of the sample's one.
fn choices_with(marks: &[&str]) -> Value {
    let mut record: Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-persona-v1-hire-app-v1.13/choices-local.json"
    ))
    .unwrap();
    let served = record["reply"]["result"]["choices"].as_array_mut().unwrap();
    for choice in served.iter_mut() {
        choice["current"] = json!(false);
    }
    if !marks.is_empty() {
        let private = served.pop().unwrap();
        for mark in marks {
            let mut choice = private.clone();
            choice["source"]["digest"] = json!(digest(mark));
            choice["selector"]["version"] = json!(digest(mark));
            served.push(choice);
        }
    }
    record["reply"].clone()
}

/// This computer's list with versions `marks` of the private persona Notes,
/// the last one the newest.
fn versions_of(marks: &[&str]) -> alfonso_core::wire::persona_authoring::private::PersonaList {
    let name = "local:persona-notes";
    let rows: Vec<Value> = marks
        .iter()
        .enumerate()
        .map(|(at, mark)| {
            let digest = digest(mark);
            json!({
                "created_at_ms": 0, "updated_at_ms": 0, "description": "Notes.",
                "digest": digest, "id": name, "name": name, "latest": at + 1 == marks.len(),
                "lineage": "<lineage>", "extends": null, "forked_from": null,
                "selectable": true, "selector": {"package": name, "version": digest},
                "slot": format!("{name}@{digest}"),
                "source": {"digest": digest, "kind": "local"},
                "title": "Desk notes", "version": at + 1,
            })
        })
        .collect();
    let reply = serde_json::to_vec(&json!({"result": {"personas": rows}})).unwrap();
    alfonso_core::wire::persona_authoring::private::list_reply(Ok(&reply)).unwrap()
}

/// A persona the person made is picked in the form's list by the title they
/// gave it, says what it is made of, and goes into the hire by the selector
/// Prefrontal's list gave, with nothing to install first.
#[test]
fn a_private_persona_is_picked_from_the_list_and_hired_with() {
    let record: Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-persona-v1-hire-app-v1.13/choices-local.json"
    ))
    .unwrap();
    let selector = record["reply"]["result"]["choices"][2]["selector"].clone();
    let choices = std::rc::Rc::new(std::cell::RefCell::new(record["reply"].clone()));
    let (mut rt, calls) = form_over(
        &choices,
        crate::panes::catalog::persona_scenes::private_versions(),
    );
    // That list has a second version of the persona, which the choices don't
    // hold: they are read again for it, once.
    settle(&mut rt, 4);
    assert_eq!(sent(&calls, Op::CoreAgentPersonaChoices).len(), 2);

    // With the version the choices hold as the newest, it can be picked.
    let version = selector["version"].as_str().unwrap().to_owned();
    let list = json!({"result": {"personas": [{
        "created_at_ms": 0, "updated_at_ms": 0, "description": "Notes.", "digest": version,
        "id": "local:persona-notes", "name": "local:persona-notes", "latest": true,
        "lineage": "<lineage>", "extends": null, "forked_from": null, "selectable": true,
        "selector": selector, "slot": format!("local:persona-notes@{version}"),
        "source": {"digest": version, "kind": "local"}, "title": "Desk notes", "version": 1,
    }]}});
    let only = alfonso_core::wire::persona_authoring::private::list_reply(Ok(&serde_json::to_vec(
        &list,
    )
    .unwrap()))
    .unwrap();
    rt.update(|s, _| crate::source::persona_list::scene(s, only));
    settle(&mut rt, 4);
    press(&mut rt, PERSONA);
    assert!(drawn(&rt, "ON THIS COMPUTER"));
    assert!(drawn(&rt, "Desk notes"));
    assert!(!drawn(&rt, "local:persona-notes"));
    press(&mut rt, &persona_key(2));
    assert!(drawn(&rt, "Desk notes"));
    until(&mut rt, "what the persona is made of is read", |s| {
        opened(s, crate::state::FIRST)
            .is_some_and(|opened| matches!(opened.form.made_of(), MadeOf::Read(_)))
    });
    let read = sent(&calls, Op::CoreAgentConfiguration).pop().unwrap();
    assert_eq!(
        read,
        json!({"personaId": format!("local:persona-notes@{version}")})
    );
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["persona"], selector);
    assert!(hires[0].get("persona_digest").is_none());
}

/// The person saves the picked persona again while the form is open. The
/// form shows the new version, and a press made for the earlier one sends
/// nothing, however it reaches the form.
#[test]
fn a_press_for_an_earlier_version_of_the_persona_hires_nobody() {
    let choices = std::rc::Rc::new(std::cell::RefCell::new(choices_with(&["a1"])));
    let (mut rt, calls) = form_over(&choices, versions_of(&["a1"]));
    press(&mut rt, PERSONA);
    press(&mut rt, &persona_key(2));
    let picked = |s: &App| opened(s, crate::state::FIRST)?.form.picked_version();
    let slot = |mark: &str| Some(format!("local:persona-notes@{}", digest(mark)));
    assert_eq!(picked(&rt.state), slot("a1"));

    // The gate counts presses now as it does in the app.
    rt.update(|s, _| {
        let mut gate = Gate::default();
        gate.set_active(
            s.windows.number(s.windows.first_id()),
            true,
            crate::gate::now(s),
        );
        *s.windows.first_mut().gate = gate;
    });
    rt.frame(1.);
    crate::gate::take_attempted();
    *choices.borrow_mut() = choices_with(&["a1", "b2"]);
    rt.update(|s, tx| {
        crate::source::persona_list::scene(s, versions_of(&["a1", "b2"]));
        let which = s.windows.first_id();
        // The list is read again, and its answer moves the pick.
        poll(s, tx);
        for reply in std::mem::take(&mut s.data.agent_dialogs.replies) {
            if let crate::source::agent_dialogs::Reply::Hire(reply) = reply {
                answered(s, which, *reply, tx);
            }
        }
        assert_eq!(
            opened(s, which).unwrap().form.picked_version(),
            Some(format!("local:persona-notes@{}", digest("b2")))
        );
        // Not drawn yet: the press doesn't even reach the gate.
        hire(s, tx);
        assert!(crate::gate::take_attempted().is_empty());
    });
    settle(&mut rt, 2);
    assert_eq!(picked(&rt.state), slot("b2"));
    // Drawn, but only just: a press on its way was meant for the one before.
    press(&mut rt, HIRE);
    assert_eq!(crate::gate::take_attempted().len(), 1);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());

    rt.frame(1.);
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(
        hires[0]["persona"],
        json!({"package": "local:persona-notes", "version": digest("b2")})
    );
}
