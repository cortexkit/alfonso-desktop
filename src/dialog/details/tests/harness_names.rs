//! The catalog's names in the Harness row's choice of where to move an
//! Alfonso. The choice names each model of the picked harness's list by the
//! catalog's name when the app holds it, and by the app's own reading of its
//! id otherwise. While the choice is open, the ids it has no answer for are
//! asked for through the same bounded cache every other model name goes
//! through, and only those of the list in sight.

use std::time::Instant;

use alfonso_core::panes::details_dialog::harness as rules;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::model_names::{ModelName, Names};

use super::*;
use crate::dialog::details::harness as row;
use crate::source::model_name_reads::wanted;
use crate::state::FIRST;

/// Routing's ids for the models Claude Code is offered on Google, in
/// routing's order.
const OPUS: &str = "google/antigravity-claude-opus-5-5";
const SONNET: &str = "google/antigravity-claude-sonnet-5-5";
const CARBON: &str = "google/antigravity-gemini-4-carbon";
const HYDROGEN: &str = "google/antigravity-gemini-4-hydrogen";
const NEON: &str = "google/antigravity-gemini-4-neon";
/// The one model Model Runner is offered.
const SOL: &str = "openai/gpt-6-2-sol";

/// The catalog's synthetic answer for `id`.
fn catalog(id: &str) -> Option<ModelName> {
    let name = match id {
        OPUS => "Claude Opus 5.5 (Antigravity)",
        SONNET => "Claude Sonnet 5.5 (Antigravity)",
        CARBON => "Gemini 4 Carbon (Antigravity)",
        HYDROGEN => "Gemini 4 Hydrogen (Antigravity)",
        NEON => "Gemini 4 Neon (Antigravity)",
        SOL => "GPT-6.2 Sol (OpenAI)",
        _ => return None,
    };
    Some(ModelName {
        name: name.into(),
        provider: None,
        variant: None,
    })
}

/// The catalog's answer to `batch`: a name for each model above, and an
/// answer with no name for any other.
fn answer(batch: &[String]) -> Names {
    batch.iter().map(|id| (id.clone(), catalog(id))).collect()
}

/// Routing's list for `harness` in its live reply's `{"result": …}` shape.
/// Claude Code's bills Gemini 4 Neon by the token and the rest to the plan.
fn routing(harness: &str) -> Value {
    let models: Vec<Value> = if harness == "broca" {
        vec![json!({"provider": "openai", "model": "gpt-6-2-sol",
            "service_tiers": ["standard"], "billing": "subscription"})]
    } else {
        [OPUS, SONNET, CARBON, HYDROGEN, NEON]
            .into_iter()
            .map(|id| {
                let (provider, model) = id.split_once('/').unwrap();
                let billing = if id == NEON {
                    "per_token"
                } else {
                    "subscription"
                };
                json!({"provider": provider, "model": model,
                    "service_tiers": ["standard"], "billing": billing})
            })
            .collect()
    };
    json!({"result": {"catalog_version": "41", "runner_module": "thalamus-harness",
        "models": models}})
}

/// The details window over Clio on OpenCode with Claude Opus 5.5, whose
/// Prefrontal offers Claude Code and Model Runner, with routing's lists
/// above.
fn antigravity_window() -> (Runtime<App>, String) {
    let (mut rt, id, calls) = window();
    rt.update(|s, _| {
        if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
            agent.name = "Clio".into();
            agent.harness = "opencode2".into();
        }
        if let Some(read) = s.data.details.by_agent.get_mut(&id) {
            read.head = Some((
                "thalamus-harness".into(),
                Selection {
                    provider: "anthropic".into(),
                    model: "claude-opus-5-5".into(),
                    variant: None,
                    service_tier: None,
                },
            ));
        }
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = match op {
                Op::RoutingHeadChoices => routing(params["harness"].as_str().unwrap()),
                Op::CoreAgentSwitchStatusWatch => json!({"kind": "resync", "switch": null}),
                Op::CoreAgentSwitchTargets => targets_answer("targets-thalamus-opencode2.json"),
                _ => return default_reply(&calls, op, params),
            };
            Ok(reply.to_string().into_bytes())
        }));
    });
    settle(&mut rt, 2);
    (rt, id)
}

/// Runs frames until `done` holds, for at most 40 frames.
fn until(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..40 {
        if done(rt) {
            return;
        }
        rt.frame(0.);
    }
    assert!(done(rt), "{what} never came");
}

fn choice(rt: &Runtime<App>) -> &rules::Chooser {
    match &opened(&rt.state, FIRST).expect("the dialog is open").page {
        Page::Harness(chooser) => chooser,
        _ => panic!("the Harness row isn't open"),
    }
}

/// The model picked in the open choice, as `provider/model`.
fn picked(rt: &Runtime<App>) -> Option<String> {
    choice(rt)
        .model()
        .map(|model| format!("{}/{}", model.provider, model.model))
}

/// The ids the window asks the catalog for that belong to either move list.
fn move_ids(rt: &Runtime<App>) -> Vec<String> {
    wanted(&rt.state, FIRST)
        .into_iter()
        .filter(|id| id.starts_with("google/antigravity-") || id == SOL)
        .collect()
}

/// What a screen reader is told of each line of the open model list, in
/// the order the list draws them.
fn drawn_models(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("details-harness-model-"))
        })
        .filter_map(|e| e.label)
        .collect()
}

/// The catalog answers, through the app's cache, everything the window
/// asks for before the choice opens, and Gemini 4 Carbon and Hydrogen, as
/// another list naming them would have had them answered.
fn warm(rt: &mut Runtime<App>, now: Instant) {
    let mut ids = wanted(&rt.state, FIRST);
    ids.extend([CARBON.to_owned(), HYDROGEN.to_owned()]);
    rt.update(move |s, _| {
        let batch = s
            .data
            .begin_model_names(&ids, now)
            .expect("the cache starts empty");
        assert!(batch.contains(&CARBON.to_owned()) && batch.contains(&HYDROGEN.to_owned()));
        s.data.finish_model_names(Ok(answer(&batch)), now);
        crate::dialog::model::names_changed(s);
    });
    settle(rt, 2);
}

/// Opens the choice once Prefrontal's targets and routing's lists are in,
/// with Claude Code picked and its models drawn.
fn open_choice(rt: &mut Runtime<App>) {
    until(rt, "the move's targets and lists", |rt| {
        opened(&rt.state, FIRST).is_some_and(|dialog| {
            matches!(dialog.targets.targets(), rules::Targets::Served(_))
                && !dialog.destinations.due()
        })
    });
    settle(rt, 2);
    press(rt, row::MOVE);
    until(rt, "Claude Code's models", |rt| {
        element(rt, |e| e.key.as_deref() == Some(row::model_key(0).as_str())).is_some()
    });
    assert_eq!(choice(rt).tile().unwrap().harness, "claude-code");
}

/// The catalog's answer to `asked` lands as the read's poll takes it.
fn deliver(rt: &mut Runtime<App>, asked: Vec<String>, now: Instant) {
    rt.update(move |s, _| {
        s.data.finish_model_names(Ok(answer(&asked)), now);
        crate::dialog::model::names_changed(s);
    });
    settle(rt, 2);
}

/// Two of Claude Code's five models already have the catalog's names. The
/// open choice asks for the other three, in one batch, and then draws all
/// five by the catalog's names, with the same billing words, the same
/// order and the same pick. Neither the rows nor a closed dialog ask for
/// any, and Model Runner's list, read but not shown, isn't asked for.
#[test]
fn the_move_choice_asks_for_the_names_it_lacks_and_draws_the_catalogs() {
    let (mut rt, id) = antigravity_window();
    show(&mut rt, &id);
    assert_eq!(move_ids(&rt), Vec::<String>::new(), "the rows ask for none");
    let now = Instant::now();
    warm(&mut rt, now);
    open_choice(&mut rt);
    // The person opens the models paid per use and picks Gemini 4 Neon.
    press(&mut rt, row::PAID);
    key(&mut rt, Key::Down);
    assert_eq!(picked(&rt).as_deref(), Some(NEON));
    assert_eq!(
        drawn_models(&rt),
        [
            "Antigravity Claude Opus 5.5, Google",
            "Antigravity Claude Sonnet 5.5, Google",
            "Gemini 4 Carbon (Antigravity), Google",
            "Gemini 4 Hydrogen (Antigravity), Google",
            "Paid per use, 1 model, open",
            "Antigravity Gemini 4 Neon, Google, Pay per token",
        ],
        "two names from the cache, three read from their ids"
    );

    let asked = wanted(&rt.state, FIRST);
    assert!(!asked.contains(&SOL.to_owned()), "Model Runner isn't shown");
    let batch = Rc::new(RefCell::new(None));
    let held = batch.clone();
    rt.update(move |s, _| *held.borrow_mut() = s.data.begin_model_names(&asked, now));
    let batch = batch.take();
    assert_eq!(
        batch,
        Some(vec![OPUS.to_owned(), SONNET.to_owned(), NEON.to_owned()]),
        "the open choice asks for the three names it lacks, in its order"
    );
    deliver(&mut rt, batch.unwrap(), now);

    assert_eq!(
        drawn_models(&rt),
        [
            "Claude Opus 5.5 (Antigravity), Google",
            "Claude Sonnet 5.5 (Antigravity), Google",
            "Gemini 4 Carbon (Antigravity), Google",
            "Gemini 4 Hydrogen (Antigravity), Google",
            "Paid per use, 1 model, open",
            "Gemini 4 Neon (Antigravity), Google, Pay per token",
        ],
        "every model by the catalog's name, its billing and place kept"
    );
    assert!(text(&rt, "Gemini 4 Neon (Antigravity)"));
    assert_eq!(picked(&rt).as_deref(), Some(NEON), "the pick is kept");
    assert!(
        element(&rt, |e| e
            .text
            .as_deref()
            .is_some_and(|words| words.contains(
                "on Claude Code with Gemini 4 Neon (Antigravity) (Pay per token). "
            )))
        .is_some(),
        "the sentence names the pick as its line does"
    );
    let asked = wanted(&rt.state, FIRST);
    rt.update(move |s, _| {
        assert_eq!(
            s.data.begin_model_names(&asked, now),
            None,
            "an answered id isn't asked again"
        );
    });

    key(&mut rt, Key::Escape);
    assert!(matches!(opened(&rt.state, FIRST).unwrap().page, Page::Rows));
    assert_eq!(move_ids(&rt), Vec::<String>::new(), "the rows ask for none");
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    settle(&mut rt, 2);
    assert!(opened(&rt.state, FIRST).is_none());
    assert_eq!(
        move_ids(&rt),
        Vec::<String>::new(),
        "a closed dialog asks for none"
    );
}

/// The person picks Model Runner while Claude Code's names are being read.
/// The answer for the list left behind changes nothing in sight and leaves
/// the pick held; Model Runner's model is asked for next, alone, and shows
/// its name; back on Claude Code every name is held, so nothing is asked.
#[test]
fn a_late_answer_for_a_list_left_behind_leaves_the_pick_held() {
    let (mut rt, id) = antigravity_window();
    show(&mut rt, &id);
    let now = Instant::now();
    warm(&mut rt, now);
    open_choice(&mut rt);
    let asked = wanted(&rt.state, FIRST);
    let batch = Rc::new(RefCell::new(None));
    let held = batch.clone();
    rt.update(move |s, _| *held.borrow_mut() = s.data.begin_model_names(&asked, now));
    let batch = batch
        .take()
        .expect("Claude Code's missing names are asked for");
    assert_eq!(batch, [OPUS, SONNET, NEON]);

    press(&mut rt, &row::tile_key(2));
    assert_eq!(choice(&rt).tile().unwrap().harness, "broca");
    assert_eq!(picked(&rt).as_deref(), Some(SOL));
    assert_eq!(move_ids(&rt), [SOL], "only the list in sight is wanted");
    let asked = wanted(&rt.state, FIRST);
    rt.update(move |s, _| {
        assert_eq!(
            s.data.begin_model_names(&asked, now),
            None,
            "one read at a time"
        );
    });

    deliver(&mut rt, batch, now);
    assert_eq!(
        choice(&rt).tile().unwrap().harness,
        "broca",
        "the pick holds"
    );
    assert_eq!(picked(&rt).as_deref(), Some(SOL));
    assert!(!text(&rt, "Gemini 4 Neon (Antigravity)"));
    assert_eq!(drawn_models(&rt), ["GPT-6.2 Sol, OpenAI"]);

    let asked = wanted(&rt.state, FIRST);
    let batch = Rc::new(RefCell::new(None));
    let held = batch.clone();
    rt.update(move |s, _| *held.borrow_mut() = s.data.begin_model_names(&asked, now));
    let batch = batch.take();
    assert_eq!(
        batch,
        Some(vec![SOL.to_owned()]),
        "the list in sight, alone"
    );
    deliver(&mut rt, batch.unwrap(), now);
    assert_eq!(drawn_models(&rt), ["GPT-6.2 Sol (OpenAI), OpenAI"]);
    assert_eq!(picked(&rt).as_deref(), Some(SOL));

    press(&mut rt, &row::tile_key(0));
    assert_eq!(choice(&rt).tile().unwrap().harness, "claude-code");
    assert!(text(&rt, "Claude Opus 5.5 (Antigravity)"));
    assert!(text(&rt, "Gemini 4 Carbon (Antigravity)"));
    let asked = wanted(&rt.state, FIRST);
    rt.update(move |s, _| {
        assert_eq!(s.data.begin_model_names(&asked, now), None);
    });
}
