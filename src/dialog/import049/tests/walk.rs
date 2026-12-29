//! Three new projects brought over on a computer that has nothing yet, each
//! walked once with the pointer and once with the keyboard alone: a program
//! that isn't there, a service nobody signed in to, one new workspace for all
//! three, and an import declined at the third.

use std::time::Duration;

use super::super::no_model;
use super::super::scenes::walk::{name_workspace, prepare as prepare_walk};
use super::super::scenes::{
    OPENCODE_FAILED, OPENCODE_INSTALLING, OPENCODE_MISSING, OPENCODE_READY, beside_pi,
};
use super::memories::{focused, key};
use super::programs::{answered, disabled, install, installs, opencode, status};
use super::*;
use crate::dialog::harness_program;

/// What the modules answer, which a test changes as it goes.
#[derive(Clone, Default)]
struct Served {
    /// Whether routing offers a model; none when it can't be read.
    models: Option<bool>,
    /// What an empty list says about why it offers no models.
    empty_reason: Option<&'static str>,
    /// The project whose check the person declines.
    declined: Option<&'static str>,
}

type Serves = Arc<Mutex<Served>>;

/// How the person acts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Pointer,
    Keyboard,
}

const BOTH: [By; 2] = [By::Pointer, By::Keyboard];

fn refusal(code: &str, message: &str) -> CallError {
    CallError::Module(
        serde_json::from_value(json!({"code": code, "message": message})).expect("a refusal"),
    )
}

fn serve(op: Op, params: &Value, served: &Served) -> Result<Vec<u8>, CallError> {
    match op {
        Op::RoutingHeadChoices => match served.models {
            Some(true) => answer(op, params, &Watch::Unknown),
            Some(false) => {
                let mut result = json!({
                    "catalog_version": "2", "runner_module": params["runner_module"], "models": [],
                });
                if let Some(reason) = served.empty_reason {
                    result["empty"] = json!({"reason": reason});
                }
                Ok(json!({"result": result}).to_string().into_bytes())
            }
            None => Err(refusal("unavailable", "Routing can’t be read right now.")),
        },
        Op::ProjectRegister
            if served
                .declined
                .is_some_and(|named| is_new_id(&params["projectId"], named)) =>
        {
            Err(refusal("operator_declined", "not worded for people"))
        }
        Op::ProjectAssignWorkspace => Ok(json!({"result": {
            "projectId": params["projectId"], "workspaceId": params["workspaceId"],
            "generation": 3, "noop": false,
        }})
        .to_string()
        .into_bytes()),
        _ => answer(op, params, &Watch::Run(name_conflict_run())),
    }
}

/// The sheet at `stage` with the programs as `programs` says and routing's
/// list held as `models`.
fn walk(
    stage: Stage,
    models: Listing,
    programs: &'static [u8],
    served: Served,
) -> (Runtime<App>, Sent, Serves) {
    let mut rt = window_of((1440., 1000.));
    let sent = Sent::default();
    let serves = Arc::new(Mutex::new(served));
    let (recorded, answers) = (sent.clone(), serves.clone());
    rt.update(move |s, _| {
        prepare_walk(s, stage, models, programs);
        opened_mut(s, crate::state::FIRST).unwrap().key = || "k".into();
        Shown::quiet(&mut s.data.harness_programs).sent = Some(Vec::new());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let calls: source::Calls = Arc::new(move |op, params| {
            recorded.lock().unwrap().push((op, params.clone()));
            serve(op, params, &answers.lock().unwrap().clone())
        });
        Shown::quiet(&mut s.data.import049).calls = Some(calls);
    });
    settle(&mut rt, 4);
    crate::gate::take_authorized();
    (rt, sent, serves)
}

/// Presses `control` the way `by` says.
fn act(rt: &mut Runtime<App>, by: By, control: &str) {
    match by {
        By::Pointer => press(rt, control),
        By::Keyboard => {
            let to = control.to_owned();
            rt.update(move |_, tx| crate::ui::focus(tx, to));
            settle(rt, 3);
            assert_eq!(focused(rt).as_deref(), Some(control), "the keyboard's way");
            key(rt, Key::Enter);
        }
    }
}

fn foot(rt: &Runtime<App>) -> Option<String> {
    words_of(rt, "import049-foot-note")
}

fn sheet(rt: &Runtime<App>) -> &Opened {
    opened(&rt.state, crate::state::FIRST).expect("the sheet")
}

fn lists_read(sent: &Sent) -> usize {
    sent_of(sent, Op::RoutingHeadChoices).len()
}

/// Lets `seconds` go by, on the window's clock and on the reads'.
fn pass(rt: &mut Runtime<App>, seconds: f64) {
    rt.update(move |s, _| s.gate_clock += seconds);
    rt.frame(seconds);
    settle(rt, 4);
}

/// Waits for the Model menu of the page's first Fonso.
fn model_menu(rt: &mut Runtime<App>) {
    for _ in 0..120 {
        if label_of(rt, &model_key(0)).is_some_and(|label| label.starts_with("Model, GPT-6 Luna")) {
            return;
        }
        rt.frame(0.05);
    }
    panic!("no model came: {:?}", label_of(rt, &model_key(0)));
}

const NONE: Listing = Listing::EMPTY;

fn empty() -> Served {
    Served {
        models: Some(false),
        ..Served::default()
    }
}

#[test]
fn a_missing_program_is_installed_from_the_page_and_its_models_come_by_themselves() {
    for by in BOTH {
        let (mut rt, sent, serves) = walk(Stage::Project(0), NONE, OPENCODE_MISSING, empty());
        rt.update(|s, _| name_workspace(s, "Home", 0));
        settle(&mut rt, 3);
        let missing = "OpenCode 2 isn’t installed yet.";
        assert_eq!(
            words_of(&rt, &no_model::key(0)).as_deref(),
            Some(missing),
            "{by:?}"
        );
        assert_eq!(foot(&rt).as_deref(), Some(missing));
        assert!(disabled(&rt, NEXT));

        // Its own dialog asks, over the sheet; Not now changes nothing and
        // gives the keyboard back.
        act(&mut rt, by, &model_key(0));
        assert!(opened(&rt.state, crate::state::FIRST).is_none(), "covered");
        assert!(installs(&rt).is_empty(), "opening it installs nothing");
        act(&mut rt, by, harness_program::CLOSE);
        assert_eq!(stage(&rt.state), Some(Stage::Project(0)));
        assert_eq!(focused(&rt), Some(model_key(0)));

        act(&mut rt, by, &model_key(0));
        act(&mut rt, by, harness_program::MAIN);
        assert_eq!(installs(&rt), install());
        assert_eq!(crate::gate::take_authorized().len(), 1);
        answered(&mut rt, opencode(OPENCODE_INSTALLING));
        act(&mut rt, by, harness_program::CLOSE);
        let installing = "Installing OpenCode 2…";
        assert_eq!(
            words_of(&rt, &no_model::key(0)).as_deref(),
            Some(installing)
        );
        assert_eq!(foot(&rt).as_deref(), Some(installing));
        assert!(rect_of(&rt, &model_key(0)).is_none(), "nothing to press");

        // A look from before the press says nothing new.
        status(&mut rt, Ok(beside_pi(OPENCODE_INSTALLING)));
        pass(&mut rt, 1.);
        status(&mut rt, Ok(beside_pi(OPENCODE_READY)));
        // Its first start takes a while, in which it offers nothing yet.
        let starting = "OpenCode 2 is still starting. Its models show in a few minutes.";
        assert_eq!(words_of(&rt, &no_model::key(0)).as_deref(), Some(starting));
        assert_eq!(foot(&rt).as_deref(), Some("OpenCode 2 is still starting."));
        let card = rect_of(&rt, "import049-alfonso-0").unwrap();
        pass(&mut rt, 5.);
        assert_eq!(words_of(&rt, &no_model::key(0)).as_deref(), Some(starting));
        serves.lock().unwrap().models = Some(true);
        pass(&mut rt, 10.);
        model_menu(&mut rt);
        let now = rect_of(&rt, "import049-alfonso-0").unwrap();
        assert!(
            now.iter()
                .zip(card)
                .all(|(now, was)| (now - was).abs() < 0.1),
            "nothing jumps: {card:?} became {now:?}"
        );
        assert_eq!(foot(&rt), None);
        assert!(!disabled(&rt, NEXT));
        settle(&mut rt, 3);
        assert_eq!(focused(&rt), Some(model_key(0)), "where the button was");
        assert_eq!(installs(&rt), install(), "installed once");
        assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
        assert!(crate::gate::take_authorized().is_empty());
        let read = lists_read(&sent);
        pass(&mut rt, 60.);
        assert_eq!(lists_read(&sent), read, "a list with models stays");
    }
}

/// The two chats of the shop run in the same program.
#[test]
fn the_offer_to_install_stands_once_on_a_page() {
    let (mut rt, _, _) = walk(Stage::Project(2), NONE, OPENCODE_MISSING, empty());
    rt.update(|s, _| name_workspace(s, "Home", 2));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &model_key(0)).is_some());
    assert!(rect_of(&rt, &model_key(1)).is_none());
    assert_eq!(
        words_of(&rt, &no_model::key(1)).as_deref(),
        Some("Its models show once OpenCode 2 is installed.")
    );
}

/// The installation may have run in another window, and routing may have
/// offered models that the program's own version no longer has.
#[test]
fn a_program_that_became_ready_has_its_list_read_again_whatever_it_held() {
    let old = Listing::plain(&[alfonso_core::panes::details_dialog::harness::Offered {
        model: alfonso_core::wire::harness_switch::ModelRef {
            provider: "openai".into(),
            model: "gpt-5".into(),
        },
        billing: alfonso_core::wire::head_model::Billing::Unknown,
    }]);
    let (mut rt, sent, _) = walk(Stage::Project(0), old, OPENCODE_FAILED, with_models());
    assert_eq!(lists_read(&sent), 0);
    rt.update(|s, _| {
        s.data.harness_programs.programs =
            alfonso_core::wire::harness_programs::Programs::shown(beside_pi(OPENCODE_READY));
    });
    model_menu(&mut rt);
    assert_eq!(lists_read(&sent), 1);
}

#[test]
fn an_empty_list_leads_to_the_sign_ins_and_is_read_again() {
    for by in BOTH {
        let (mut rt, sent, serves) = walk(Stage::Project(0), NONE, OPENCODE_READY, empty());
        rt.update(|s, _| name_workspace(s, "Home", 0));
        settle(&mut rt, 3);
        let says = "No sign-in or key here works with OpenCode 2.";
        assert_eq!(
            words_of(&rt, &no_model::key(0)).as_deref(),
            Some(says),
            "{by:?}"
        );
        assert_eq!(foot(&rt).as_deref(), Some("No model for Notes yet."));

        // While the page is shown the list is read again, soon at first, and
        // the words don't blink meanwhile.
        let due = models_due(&rt.state).expect("a read to come");
        assert!(due <= Duration::from_secs(5) && due > Duration::from_secs(4));
        pass(&mut rt, 4.);
        assert_eq!(lists_read(&sent), 0);
        pass(&mut rt, 1.);
        assert_eq!(lists_read(&sent), 1);
        for reads in 2..=12 {
            pass(&mut rt, 10.);
            assert_eq!(lists_read(&sent), reads);
            assert_eq!(words_of(&rt, &no_model::key(0)).as_deref(), Some(says));
        }
        pass(&mut rt, 10.);
        pass(&mut rt, 14.);
        assert_eq!(lists_read(&sent), 13, "after two minutes less often");
        pass(&mut rt, 1.);
        let read = lists_read(&sent);
        assert_eq!(read, 14, "and it goes on");
        // The window comes forward again.
        rt.update(|s, tx| crate::gate::focus(s, false, tx));
        settle(&mut rt, 2);
        rt.update(|s, tx| crate::gate::focus(s, true, tx));
        settle(&mut rt, 2);
        assert_eq!(lists_read(&sent), read + 1, "at once");
        // Another page needs no model, so nothing is read for it.
        act(&mut rt, by, BACK);
        assert_eq!(models_due(&rt.state), None);
        pass(&mut rt, 60.);
        assert_eq!(lists_read(&sent), read + 1);
        act(&mut rt, by, NEXT);
        assert_eq!(lists_read(&sent), read + 2, "coming to the page reads it");

        act(&mut rt, by, &model_key(0));
        assert!(opened(&rt.state, crate::state::FIRST).is_none());
        assert_eq!(
            rt.state.view_of(crate::state::FIRST).template_name(),
            crate::panes::sign_ins::TITLE
        );
        serves.lock().unwrap().models = Some(true);
        rt.update(open);
        model_menu(&mut rt);
        assert_eq!(stage(&rt.state), Some(Stage::Project(0)));
        assert_eq!(sheet(&rt).setup.projects[0].alfonsos[0].name, "Notes");
        assert_eq!(foot(&rt), None);
        assert!(crate::gate::take_authorized().is_empty());
    }
}

#[test]
fn a_list_that_cant_be_read_says_why_and_tries_again() {
    for by in BOTH {
        let failed = Listing::Failed("Routing can’t be read right now.".into());
        let (mut rt, sent, serves) =
            walk(Stage::Project(0), failed, OPENCODE_READY, Served::default());
        let words = |rt: &Runtime<App>| words_of(rt, &no_model::key(0));
        let why = Some("Routing can’t be read right now.".to_owned());
        assert_eq!(words(&rt), why, "{by:?}");
        act(&mut rt, by, &model_key(0));
        assert_eq!((lists_read(&sent), words(&rt)), (1, why));
        assert_eq!(focused(&rt), Some(model_key(0)), "to press it again");
        // By itself it goes less and less often while it fails.
        pass(&mut rt, 30.);
        assert_eq!(lists_read(&sent), 2);
        pass(&mut rt, 30.);
        assert_eq!(lists_read(&sent), 2);
        serves.lock().unwrap().models = Some(true);
        act(&mut rt, by, &model_key(0));
        model_menu(&mut rt);
        assert_eq!(lists_read(&sent), 3);
    }
}

/// Picks the row `words` of the menu that is open, `down` rows below the one
/// the keyboard starts on.
fn pick(rt: &mut Runtime<App>, by: By, words: &str, down: usize) {
    settle(rt, 4);
    match by {
        By::Pointer => {
            let row = rt
                .elements()
                .into_iter()
                .rfind(|e| !e.exiting && e.text.as_deref() == Some(words))
                .unwrap_or_else(|| panic!("no {words} in the menu"))
                .rect;
            click(rt, row);
            settle(rt, 4);
        }
        By::Keyboard => {
            for _ in 0..down {
                key(rt, Key::Down);
            }
            key(rt, Key::Enter);
        }
    }
}

fn workspace_shown(rt: &Runtime<App>) -> Option<String> {
    label_of(rt, WORKSPACE)
}

fn with_models() -> Served {
    Served {
        models: Some(true),
        ..Served::default()
    }
}

#[test]
fn one_new_workspace_goes_through_all_three_projects() {
    for by in BOTH {
        let (mut rt, sent, _) = walk(Stage::Chats, NONE, OPENCODE_READY, with_models());
        act(&mut rt, by, NEXT);
        model_menu(&mut rt);
        assert_eq!(foot(&rt).as_deref(), Some("Pick a workspace."));
        act(&mut rt, by, WORKSPACE);
        pick(&mut rt, by, setup::NEW_WORKSPACE, 1);
        assert_eq!(foot(&rt).as_deref(), Some("Name the new workspace."));
        assert_eq!(focused(&rt).as_deref(), Some(NEW_WORKSPACE), "{by:?}");
        key(&mut rt, Key::Text("Home".into()));
        act(&mut rt, by, NEXT);

        assert_eq!(stage(&rt.state), Some(Stage::Project(1)));
        assert_eq!(workspace_shown(&rt).as_deref(), Some("Workspace, Home"));
        assert!(rect_of(&rt, NEW_WORKSPACE).is_none(), "nothing to type");
        assert!(!disabled(&rt, NEXT));
        // The menu has it over New workspace…, marked as new.
        act(&mut rt, by, WORKSPACE);
        settle(&mut rt, 4);
        let at = |rt: &Runtime<App>, words: &str| {
            rt.elements()
                .into_iter()
                .rfind(|e| !e.exiting && e.text.as_deref() == Some(words))
                .unwrap_or_else(|| panic!("no {words}"))
                .rect[1]
        };
        assert!(at(&rt, "Home") < at(&rt, "new"));
        assert!(at(&rt, "new") < at(&rt, setup::NEW_WORKSPACE));
        // Another one, and then the first again.
        pick(&mut rt, by, setup::NEW_WORKSPACE, 1);
        assert_eq!(foot(&rt).as_deref(), Some("Name the new workspace."));
        act(&mut rt, by, WORKSPACE);
        settle(&mut rt, 4);
        if by == By::Keyboard {
            key(&mut rt, Key::Up);
            key(&mut rt, Key::Enter);
        } else {
            pick(&mut rt, by, "Home", 0);
        }
        assert_eq!(workspace_shown(&rt).as_deref(), Some("Workspace, Home"));
        act(&mut rt, by, NEXT);
        assert_eq!(stage(&rt.state), Some(Stage::Project(2)));
        assert_eq!(workspace_shown(&rt).as_deref(), Some("Workspace, Home"));

        // Renamed on its own page, it is renamed for all of them.
        act(&mut rt, by, BACK);
        act(&mut rt, by, BACK);
        assert_eq!(stage(&rt.state), Some(Stage::Project(0)));
        if by == By::Pointer {
            press(&mut rt, NEW_WORKSPACE);
        } else {
            rt.update(|_, tx| crate::ui::focus(tx, NEW_WORKSPACE));
            settle(&mut rt, 3);
        }
        key(&mut rt, Key::End);
        key(&mut rt, Key::Text("stead".into()));
        for _ in 0..2 {
            act(&mut rt, by, NEXT);
            assert_eq!(
                workspace_shown(&rt).as_deref(),
                Some("Workspace, Homestead"),
                "{by:?}"
            );
        }
        act(&mut rt, by, NEXT);
        assert_eq!(stage(&rt.state), Some(Stage::Review));
        assert_eq!(
            words_of(&rt, "import049-review-about").as_deref(),
            Some("Import makes 4 Fonsos in 3 projects, in the new workspace Homestead.")
        );
        assert_eq!(drawn(&rt, "Homestead workspace · new project"), 3);

        act(&mut rt, by, IMPORT);
        let made = sent_of(&sent, Op::ProjectAssignWorkspace);
        assert_eq!(made.len(), 1, "one workspace");
        assert_eq!(made[0]["workspaceName"], "Homestead");
        let registered: Vec<Value> = sent_of(&sent, Op::ProjectRegister)
            .iter()
            .map(|one| one["workspaceId"].clone())
            .collect();
        let id = made[0]["workspaceId"].clone();
        assert_eq!(registered, [Value::Null, id.clone(), id]);
        assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
    }
}

#[test]
fn an_import_declined_at_the_third_project_says_so_and_goes_on_from_there() {
    for by in BOTH {
        let served = Served {
            declined: Some("pj-shop"),
            ..with_models()
        };
        let (mut rt, sent, serves) = walk(Stage::Project(2), NONE, OPENCODE_READY, served);
        rt.update(|s, _| {
            name_workspace(s, "Home", 2);
            source::read_again(s, "opencode2");
        });
        model_menu(&mut rt);
        act(&mut rt, by, NEXT);
        act(&mut rt, by, IMPORT);
        until(&mut rt, "Review again", |s| {
            opened(s, crate::state::FIRST).is_some_and(|sheet| {
                sheet.stage == Stage::Review
                    && sheet
                        .launching
                        .as_ref()
                        .is_some_and(|one| one.failure.is_some())
            })
        });
        settle(&mut rt, 4);
        assert_eq!(
            foot(&rt).as_deref(),
            Some("You declined “Verify it’s you” for shop."),
            "{by:?}"
        );
        assert_eq!(
            words_of(&rt, "import049-refused").as_deref(),
            Some(
                "You declined “Verify it’s you” for shop. Press Import again to go on; it asks \
                 only for what’s left."
            )
        );
        let card = rect_of(&rt, "import049-review-2").unwrap();
        let why = rect_of(&rt, "import049-refused").unwrap();
        assert!(why[1] > card[1] && why[1] < card[1] + card[3], "its card");
        for (at, added) in [true, true, false].into_iter().enumerate() {
            let key = format!("import049-added-{at}");
            assert_eq!(rect_of(&rt, &key).is_some(), added, "{key}");
        }
        assert_eq!(focused(&rt).as_deref(), Some(IMPORT), "to press it again");
        assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
        assert_eq!(sent_of(&sent, Op::ProjectRegister).len(), 3);

        serves.lock().unwrap().declined = None;
        act(&mut rt, by, IMPORT);
        let registered = sent_of(&sent, Op::ProjectRegister);
        assert_eq!(registered.len(), 4, "only the shop is sent again");
        assert!(is_new_id(&registered[3]["projectId"], "pj-shop"));
        assert_eq!(sent_of(&sent, Op::ProjectAssignWorkspace).len(), 1);
        assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
        assert_eq!(
            crate::gate::take_authorized().len(),
            2,
            "a press for each try"
        );
    }
}

/// Where the registry takes several projects at once, one press sends one
/// request for all three, and nothing says that the person is asked more than
/// once.
#[test]
fn one_check_adds_all_three_projects() {
    for by in BOTH {
        let (mut rt, sent, _) = walk(Stage::Review, NONE, OPENCODE_READY, with_models());
        let log = sent.clone();
        let asked = Arc::new(Mutex::new(0));
        rt.update(move |s, _| {
            name_workspace(s, "Home", 2);
            source::read_again(s, "opencode2");
            let held = Shown::quiet(&mut s.data.import049);
            held.registers_together = true;
            held.calls = Some(Arc::new(move |op, params| {
                log.lock().unwrap().push((op, params.clone()));
                if op != Op::ProjectRegisterMany {
                    return serve(op, params, &with_models());
                }
                let mut asked = asked.lock().unwrap();
                *asked += 1;
                match *asked {
                    1 => Err(refusal("operator_declined", "not worded for people")),
                    2 => Ok(together(params, &[("shop", "repository_owned")])
                        .to_string()
                        .into_bytes()),
                    _ => Ok(together(params, &[]).to_string().into_bytes()),
                }
            }));
        });
        settle(&mut rt, 6);
        let sent_many = |sent: &Sent| sent_of(sent, Op::ProjectRegisterMany);
        let back = |rt: &mut Runtime<App>| {
            until(rt, "Review again", |s| stage(s) == Some(Stage::Review));
            settle(rt, 4);
        };
        act(&mut rt, by, IMPORT);
        back(&mut rt);
        let declined = "You declined “Verify it’s you”.";
        assert_eq!(foot(&rt).as_deref(), Some(declined), "{by:?}");
        assert_eq!(
            words_of(&rt, "import049-refused-all"),
            Some(format!(
                "{declined} Press Import again to go on; it asks only for what’s left."
            ))
        );
        assert_eq!(focused(&rt).as_deref(), Some(IMPORT));

        act(&mut rt, by, IMPORT);
        back(&mut rt);
        let why = "shop wasn’t added. Another project already uses this repository.";
        assert_eq!(foot(&rt).as_deref(), Some(why));
        assert_eq!(words_of(&rt, "import049-refused").as_deref(), Some(why));
        assert!(rect_of(&rt, "import049-refused-all").is_none());
        for (at, added) in [true, true, false].into_iter().enumerate() {
            let key = format!("import049-added-{at}");
            assert_eq!(rect_of(&rt, &key).is_some(), added, "{key}");
        }
        assert!(sent_of(&sent, Op::CoreImportStart).is_empty());

        act(&mut rt, by, IMPORT);
        let many = sent_many(&sent);
        assert_eq!(many.len(), 3);
        assert_eq!(many[0], many[1], "the declined request again");
        assert_eq!(many[2]["projects"].as_array().unwrap().len(), 1);
        assert!(is_new_id(&many[2]["projects"][0]["projectId"], "pj-shop"));
        assert_eq!(many[2]["newWorkspaces"], json!([]));
        assert!(sent_of(&sent, Op::ProjectRegister).is_empty());
        assert!(sent_of(&sent, Op::ProjectAssignWorkspace).is_empty());
        assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
        assert_eq!(crate::gate::take_authorized().len(), 3, "one a press");
    }
}

#[test]
fn setup_offer_on_import_project_refusals_keeps_other_stops_and_successes() {
    use super::setup_offer::{finish_setup, refusal as presence_refusal};
    for (all, button) in [
        (true, "import049-all-setup-operator-prompt"),
        (false, "import049-2-setup-operator-prompt"),
    ] {
        let (mut rt, sent, _) = walk(Stage::Review, NONE, OPENCODE_READY, with_models());
        let log = sent.clone();
        rt.update(move |s, _| {
            crate::dialog::setup::operator_prompt_scenes::service_setup_required(s);
            name_workspace(s, "Home", 2);
            source::read_again(s, "opencode2");
            let held = Shown::quiet(&mut s.data.import049);
            held.registers_together = true;
            held.calls = Some(Arc::new(move |op, params| {
                log.lock().unwrap().push((op, params.clone()));
                if op != Op::ProjectRegisterMany {
                    return serve(op, params, &with_models());
                }
                if all {
                    Err(presence_refusal("setup_required"))
                } else {
                    Ok(together(
                        params,
                        &[
                            ("garden", "repository_owned"),
                            ("shop", "operator_presence_unavailable"),
                        ],
                    )
                    .to_string()
                    .into_bytes())
                }
            }));
        });
        settle(&mut rt, 6);
        press(&mut rt, IMPORT);
        until(&mut rt, "back at the review", |s| {
            stage(s) == Some(Stage::Review)
        });
        settle(&mut rt, 4);
        assert!(rect_of(&rt, button).is_some());
        assert!(rect_of(&rt, "import049-foot-setup-operator-prompt").is_none());
        finish_setup(&mut rt, button);
        assert_eq!(sent_of(&sent, Op::ProjectRegisterMany).len(), 1);
        assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
        if !all {
            assert!(rect_of(&rt, "import049-added-0").is_some());
            assert!(words_of(&rt, "import049-refused").is_some_and(|why| why.contains("Another project already uses this repository")));
        }
    }
}

/// The control that has the keyboard after Tab, or Shift+Tab.
fn tab(rt: &mut Runtime<App>, back: bool) -> Option<String> {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: back,
            ..Mods::default()
        },
    });
    settle(rt, 4);
    focused(rt)
}

/// However many chats there are, the list is one stop: Tab comes to the row
/// the keyboard was on last and goes on to what follows the list.
#[test]
fn a_long_list_of_chats_is_one_stop_for_tab() {
    let (mut rt, sent, _) = walk(Stage::Chats, NONE, OPENCODE_READY, empty());
    rt.update(|s, _| {
        let scan = s.data.import049.scan.as_mut().unwrap().as_mut().unwrap();
        let sample = scan.chats[0].clone();
        for i in 0..237 {
            let mut chat = sample.clone();
            chat.session = format!("extra-{i}");
            chat.title = format!("Chat {i}");
            scan.chats.push(chat);
        }
    });
    settle(&mut rt, 4);
    rt.update(|_, tx| crate::ui::focus(tx, chat_key(0)));
    settle(&mut rt, 3);
    for (pressed, row) in [
        (Key::Down, 1),
        (Key::PageDown, 11),
        (Key::Up, 10),
        (Key::PageUp, 0),
        (Key::End, 240),
        (Key::Down, 240),
        (Key::Home, 0),
        (Key::PageDown, 10),
    ] {
        key(&mut rt, pressed);
        assert_eq!(focused(&rt), Some(chat_key(row)));
    }
    let picked = |rt: &Runtime<App>| words_of(rt, "import049-about");
    let before = picked(&rt);
    key(&mut rt, Key::Text(" ".into()));
    assert_ne!(picked(&rt), before, "Space ticks the row");
    assert_eq!(tab(&mut rt, false).as_deref(), Some(BACK));
    assert_eq!(tab(&mut rt, true), Some(chat_key(10)), "back at its row");
    let above = tab(&mut rt, true).unwrap();
    assert!(!above.starts_with("import049-chat-"), "{above}");
    assert_eq!(tab(&mut rt, false), Some(chat_key(10)));
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
}

/// So are the rows of a run, with the button of the row that is on.
#[test]
fn the_rows_of_a_run_are_one_stop_with_their_button() {
    let run = stopped_copy(true);
    let (mut rt, _) = window(Stage::Import, Some(run.clone()), Watch::Run(run));
    rt.update(|_, tx| crate::ui::focus(tx, row_key("r-kb")));
    settle(&mut rt, 3);
    key(&mut rt, Key::End);
    key(&mut rt, Key::Up);
    assert_eq!(focused(&rt), Some(row_key("r-hook")));
    assert_eq!(tab(&mut rt, false), Some(row_button_key("r-hook")));
    let next = tab(&mut rt, false).unwrap();
    assert!(!next.starts_with("import049-row-"), "{next}");
    assert_eq!(tab(&mut rt, true), Some(row_button_key("r-hook")));
    assert_eq!(tab(&mut rt, true), Some(row_key("r-hook")));
}

fn shop() -> String {
    super::super::scenes::folder("shop")
}

/// The shop's folder is gone: its page and the review say so before anything
/// is sent, and without it the others go.
#[test]
fn a_project_whose_folder_is_gone_can_be_left_out() {
    for by in BOTH {
        let (mut rt, sent, _) = walk(Stage::Project(1), NONE, OPENCODE_READY, with_models());
        rt.update(|s, _| {
            name_workspace(s, "Home", 2);
            source::read_again(s, "opencode2");
            Shown::quiet(&mut s.data.import049).gone = [shop()].into();
        });
        model_menu(&mut rt);
        act(&mut rt, by, NEXT);
        settle(&mut rt, 3);
        assert_eq!(
            words_of(&rt, &folders::words_key(2)).as_deref(),
            Some(
                "The folder ~/Work/shop isn’t there any more. Choose another one, or leave this \
                 project out."
            ),
            "{by:?}"
        );
        assert_eq!(
            foot(&rt).as_deref(),
            Some("This project’s folder isn’t there any more.")
        );
        assert!(disabled(&rt, NEXT));
        // The review says it too, and doesn't ask the person for nothing.
        rt.update(|s, _| opened_mut(s, crate::state::FIRST).unwrap().stage = Stage::Review);
        settle(&mut rt, 4);
        assert_eq!(
            foot(&rt).as_deref(),
            Some("The folder of shop isn’t there any more.")
        );
        act(&mut rt, by, IMPORT);
        assert!(sent_of(&sent, Op::ProjectRegister).is_empty());

        act(&mut rt, by, &folders::leave_key(2));
        assert_eq!(stage(&rt.state), Some(Stage::Review));
        assert_eq!(foot(&rt), None);
        assert_eq!(focused(&rt).as_deref(), Some(IMPORT));
        act(&mut rt, by, IMPORT);
        assert_eq!(sent_of(&sent, Op::ProjectRegister).len(), 2);
        let starts = sent_of(&sent, Op::CoreImportStart);
        assert_eq!(starts[0]["projects"].as_array().unwrap().len(), 2);
    }
}

/// Only the registry finds out that the folder is gone, when it is asked to add
/// the project. The import stops at that project, and the project's
/// chats go into another folder.
#[test]
fn a_refused_folder_can_be_changed_and_the_import_goes_on() {
    let (mut rt, sent, _) = walk(Stage::Review, NONE, OPENCODE_READY, with_models());
    let log = sent.clone();
    rt.update(move |s, _| {
        name_workspace(s, "Home", 2);
        source::read_again(s, "opencode2");
        let held = Shown::quiet(&mut s.data.import049);
        let shop = shop();
        held.calls = Some(Arc::new(move |op, params| {
            log.lock().unwrap().push((op, params.clone()));
            if op == Op::ProjectRegister && params["roots"][0] == shop.as_str() {
                return Err(refusal("root_not_found", "no such folder"));
            }
            serve(op, params, &with_models())
        }));
    });
    settle(&mut rt, 6);
    press(&mut rt, IMPORT);
    until(&mut rt, "Review again", |s| stage(s) == Some(Stage::Review));
    settle(&mut rt, 4);
    assert_eq!(
        foot(&rt).as_deref(),
        Some("The folder of shop isn’t there any more.")
    );
    assert!(rect_of(&rt, &folders::choose_key(2)).is_some());
    assert!(rect_of(&rt, "import049-refused").is_none(), "said once");
    let other = super::super::scenes::folder("corner-shop");
    let to = other.clone();
    rt.update(move |s, tx| {
        let window = s.windows.first_id();
        folders::chosen(s, window, &GroupKey::Folder(shop()), &to, tx);
    });
    settle(&mut rt, 4);
    assert_eq!(foot(&rt), None);
    let stays = alfonso_core::panes::import049::gone::REMEMBERED;
    assert_eq!(drawn(&rt, stays), 1);
    press(&mut rt, IMPORT);
    let registered = sent_of(&sent, Op::ProjectRegister);
    assert_eq!(registered.len(), 4, "the first two aren't sent again");
    assert_eq!(registered[3]["roots"], json!([other]));
    assert_eq!(registered[3]["name"], "corner-shop");
    let starts = sent_of(&sent, Op::CoreImportStart);
    assert_eq!(starts.len(), 1);
    let moved = &starts[0]["projects"][2];
    assert_eq!(moved["head"]["name"], "Till");
    assert_eq!(moved["head"]["folder"], other.as_str());
}

/// While the app has no connection a press says so, and the next one, once
/// it is back, goes.
#[test]
fn try_again_without_a_connection_says_so_and_the_run_is_read_anew_after_it() {
    let run = stopped_copy(true);
    let (mut rt, sent) = window(Stage::Import, Some(run.clone()), Watch::Run(run));
    settle(&mut rt, 4);
    let calls = Shown::peek(&rt.state.data.import049).calls.clone();
    rt.update(|s, _| Shown::quiet(&mut s.data.import049).calls = None);
    press(&mut rt, &row_button_key("r-hook"));
    let row = label_of(&rt, &row_key("r-hook")).unwrap();
    assert!(
        row.contains(
            "Alfonso isn’t connected to CortexKit right now, so nothing was sent. Try again \
             once it is back."
        ),
        "{row}"
    );
    assert!(sent_of(&sent, Op::CoreImportRetry).is_empty());
    let watched = sent_of(&sent, Op::CoreImportWatch).len();
    rt.update(move |s, _| {
        Shown::quiet(&mut s.data.import049).calls = calls;
        crate::source::connection::connection_changed(
            &mut s.data,
            subc_client_rs::ConnectionState::Restored { epoch: 2 },
        );
    });
    settle(&mut rt, 4);
    assert_eq!(
        sent_of(&sent, Op::CoreImportWatch).len(),
        watched + 1,
        "the run is read and watched anew"
    );
    press(&mut rt, &row_button_key("r-hook"));
    assert_eq!(sent_of(&sent, Op::CoreImportRetry).len(), 1);
}

/// Once routing has surely looked at a program that became ready, an empty list
/// no longer counts as one that is still to be filled, and the sign-ins are
/// offered.
#[test]
fn a_program_counts_as_starting_until_routing_has_looked_at_it() {
    let (mut rt, _, _) = walk(Stage::Project(0), NONE, OPENCODE_FAILED, empty());
    rt.update(|s, _| {
        s.data.harness_programs.programs =
            alfonso_core::wire::harness_programs::Programs::shown(beside_pi(OPENCODE_READY));
    });
    settle(&mut rt, 4);
    let words = |rt: &Runtime<App>| words_of(rt, &no_model::key(0)).unwrap();
    let starting = "OpenCode 2 is still starting. Its models show in a few minutes.";
    assert_eq!(words(&rt), starting);
    assert_eq!(
        label_of(&rt, &model_key(0)).as_deref(),
        Some("Open Sign-ins & keys")
    );
    let looked = alfonso_core::wire::harness_programs::NOT_LOOKED_AT.as_secs_f64();
    pass(&mut rt, looked - 5.);
    assert_eq!(words(&rt), starting);
    pass(&mut rt, 5.);
    assert!(words(&rt).starts_with("No sign-in or key here works with OpenCode 2."));
    assert!(
        rect_of(&rt, &model_key(0)).is_some(),
        "Open Sign-ins & keys"
    );
}

#[test]
fn definite_no_login_fits_offers_sign_ins_at_once_and_keeps_import_choices() {
    let served = Served {
        empty_reason: Some("no_login_fits"),
        ..empty()
    };
    let (mut rt, sent, serves) = walk(Stage::Project(2), NONE, OPENCODE_FAILED, served);
    rt.update(|s, _| {
        crate::dialog::empty_models::sample_routing_version(s, "0.1.2");
        name_workspace(s, "My shops", 2);
        s.data.harness_programs.programs =
            alfonso_core::wire::harness_programs::Programs::shown(beside_pi(OPENCODE_READY));
    });
    until(&mut rt, "the first list after installation", |s| {
        s.data.import049.fresh.contains("opencode2")
            && matches!(s.data.import049.models.get("opencode2"), Some(Listing::Read(list))
                if list.empty_reason() == Some(alfonso_core::wire::head_model::EmptyReason::NoLoginFits))
    });
    let words = "No sign-in or key here works with OpenCode 2.";
    assert_eq!(words_of(&rt, &no_model::key(0)).as_deref(), Some(words));
    assert_eq!(foot(&rt).as_deref(), Some("No model for Till yet."));
    assert!(disabled(&rt, NEXT));
    assert_eq!(
        label_of(&rt, &model_key(0)).as_deref(),
        Some("Open Sign-ins & keys")
    );
    let choices = sheet(&rt).setup.clone();
    act(&mut rt, By::Pointer, &model_key(0));
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).template_name(),
        crate::panes::sign_ins::TITLE
    );

    let before = lists_read(&sent);
    rt.update(open);
    assert_eq!(stage(&rt.state), Some(Stage::Project(2)));
    assert_eq!(sheet(&rt).setup, choices);
    until(&mut rt, "the list after returning", |s| {
        lists_read(&sent) > before
            && matches!(s.data.import049.models.get("opencode2"), Some(Listing::Read(list))
                if list.empty_reason() == Some(alfonso_core::wire::head_model::EmptyReason::NoLoginFits))
    });
    settle(&mut rt, 4);
    assert_eq!(words_of(&rt, &no_model::key(0)).as_deref(), Some(words));

    serves.lock().unwrap().models = Some(true);
    pass(&mut rt, 10.);
    model_menu(&mut rt);
    assert_eq!(sheet(&rt).setup, choices);
    assert!(!disabled(&rt, NEXT));
    act(&mut rt, By::Pointer, NEXT);
    assert_eq!(stage(&rt.state), Some(Stage::Review));
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn the_first_page_offers_sign_ins_without_moving_or_disabling_pick_chats() {
    let served = Served {
        empty_reason: Some("no_login_fits"),
        ..empty()
    };
    let (mut rt, sent, _) = walk(Stage::Found, NONE, OPENCODE_READY, served);
    let button = "import049-found-sign-ins";
    let note = "import049-found-models-note";
    rt.update(|s, _| {
        opened_mut(s, crate::state::FIRST).unwrap().setup = Default::default();
        Shown::apply(&mut s.data.import049, |held| {
            held.models.clear();
            true
        });
    });
    settle(&mut rt, 4);
    let next = rect_of(&rt, NEXT).unwrap();
    let scan = rect_of(&rt, SCAN).unwrap();
    assert!(!disabled(&rt, NEXT));
    assert!(rect_of(&rt, button).is_none());

    let previous_reads = lists_read(&sent);
    rt.update(|s, _| crate::dialog::empty_models::sample_routing_version(s, "0.1.2"));
    until(&mut rt, "the first page’s model list", |s| {
        matches!(
            s.data.import049.models.get("opencode2"),
            Some(Listing::Read(_))
        )
    });
    settle(&mut rt, 4);
    assert_eq!(lists_read(&sent), previous_reads + 1);
    assert_eq!(
        words_of(&rt, note).as_deref(),
        Some(
            "No sign-in or key here works with the programs your Fonsos need. Add one, or sign in again."
        )
    );
    assert_eq!(
        label_of(&rt, button).as_deref(),
        Some("Open Sign-ins & keys")
    );
    assert_eq!(rect_of(&rt, NEXT), Some(next));
    assert_eq!(rect_of(&rt, SCAN), Some(scan));
    assert!(!disabled(&rt, NEXT));
    act(&mut rt, By::Keyboard, button);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).template_name(),
        crate::panes::sign_ins::TITLE
    );
    rt.update(open);
    assert_eq!(stage(&rt.state), Some(Stage::Found));
    settle(&mut rt, 4);
    act(&mut rt, By::Pointer, NEXT);
    assert_eq!(stage(&rt.state), Some(Stage::Chats));
    assert!(crate::gate::take_authorized().is_empty());
}
