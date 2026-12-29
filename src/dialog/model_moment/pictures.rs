use super::*;

use crate::screen_tests::{gpu::Pictures, rect_of, settle, window_of};
use model_change::{Language, ModelChange, ModelFrom, Price};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Example {
    Running,
    Waiting,
    Quick,
    Pending,
    Blocked,
    Failed,
}

fn show(example: Example, file: &str, expected: &[&str]) {
    let quick = example == Example::Quick;
    let (width, height) = if file == "small" {
        (980, 640)
    } else {
        (1100, 760)
    };
    let mut rt = window_of((width as f32, height as f32));
    rt.update(|s, _| {
        s.test_layout_only = true;
        let which = s.windows.first_id();
        s.windows.get_mut(which).gate.look_only();
        let agent = crate::dialog::agent_scenes::agent(s, true);
        let target = For::Fonso {
            destination: ChatDestination::of(&s.data, &agent), agent, runner: "broca".into(), picker: String::new(),
        };
        let mut current = named(s, &Selection::plain("anthropic", "claude-opus-5-6"));
        current.name = "Claude Opus 5.6".into();
        current.full.pieces = vec![sentences::Piece::Words("Claude Opus 5.6 · High effort".into())];
        let mut picked = named(s, &Selection::plain("openai", "gpt-5-6"));
        picked.name = "GPT-5.6".into();
        if file == "small" {
            picked.name = "The Longest Model Name In The Picker With More Words To Wrap".into();
            current.name = "The Other Model With A Name That Leaves Less Room For A Button".into();
            current.full.pieces = vec![sentences::Piece::Words(format!("{} · High effort", current.name))];
        }
        let facts = Facts {
            language: Language::English,
            about: if quick { About::ThisChat } else if file == "small" {
                About::Fonso("Clio With A Name Long Enough To Wrap In A Narrow Window".into())
            } else { About::Fonso("Clio".into()) },
            picked, current,
            pays: if quick {
                Pays::ByUse(Some(Price { nanos_per_million: 5_000_000_000, currency: "USD".into() }))
            } else { Pays::Plan(Some("ChatGPT".into())) },
            turn: if example == Example::Waiting {
                Turn::WaitingForLimit { run_id: Some("running".into()), resets_at_ms: Some(64_800_000) }
            } else { Turn::Running { run_id: Some("running".into()) } },
        };
        let waiting = (example == Example::Pending).then(|| ModelChange {
            running: facts.current.selection.clone(), from: ModelFrom::NextRun, since_ms: 0, failed: None,
        });
        let (mut choosing, does) = if let Some(waiting) = waiting.clone() {
            Choosing::waiting(waiting, facts.clone())
        } else {
            let (choosing, does) = Choosing::pick(facts.clone());
            (choosing, Some(does))
        };
        let Some(Does::Read(ask)) = does else { panic!("the examples read costs") };
        if example == Example::Failed {
            choosing.costs(ask, CostsAnswer::Lost);
        } else {
            let mut effects = vec![json!({"code":"cache_lost", "values":{"tokens_at_most": if quick { 28_000 } else { 654_000 }}})];
            if !quick { effects.insert(0, json!({"code":"reasoning_lost"})); }
            if example == Example::Running { effects.push(json!({"code":"attachments_unreadable","values":{"pictures":3,"documents":0}})); }
            let mut next = effects.clone();
            if !quick { next.push(json!({"code":"turn_reasoning_lost"})); }
            if example == Example::Blocked {
                let blocked = serde_json::from_slice::<Value>(include_bytes!("../../../fixtures/thalamus-model-change-costs-v1-pretag-2/not-offered.reply.json")).unwrap();
                let cause = blocked["next_step"][0].clone();
                next.insert(0, cause.clone());
                effects.insert(0, cause);
            }
            let reply = json!({"ask":true,"basis":"running/pick","current":facts.current.selection,"model":facts.picked.selection,"next_step":next,"next_run":effects});
            choosing.costs(ask, CostsAnswer::Answer(&serde_json::to_vec(&reply).unwrap()));
        }
        let mut choice = Choice {
            id: 1, version: 0, picker: None, target, picked: to_wire(facts.picked.selection.clone()), facts,
            waiting, choosing, token: None, pressed_at: None, ask: None, reveal: None, sheet: None, intent: None,
        };
        s.open_dialog(which, Dialog::ModelMoment);
        choice.sheet(s, which);
        *s.windows.get_mut(which).model_moment = Some(Box::new(choice));
    });
    settle(&mut rt, 8);
    for button in expected {
        let [x, y, w, h] = rect_of(&rt, &format!("model-time-{button}"))
            .unwrap_or_else(|| panic!("{file}: {button}"));
        assert!(x >= 0. && y >= 0. && x + w <= width as f32 && y + h <= height as f32);
    }
    let Some(dir) = std::env::var_os("ALFONSO_MODEL_MOMENT_PICTURES") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let [x, y, w, h] = rect_of(&rt, crate::dialog::SURFACE).unwrap();
    let (left, top) = (
        (x as usize).saturating_sub(10),
        (y as usize).saturating_sub(10),
    );
    let (right, bottom) = (
        ((x + w) as usize + 10).min(width as usize),
        ((y + h) as usize + 10).min(height as usize),
    );
    let pixels = Pictures::sized(width, height).capture(&mut rt);
    let crop: Vec<u8> = (top..bottom)
        .flat_map(|y| {
            let stride = y * width as usize;
            pixels[(stride + left) * 4..(stride + right) * 4]
                .iter()
                .copied()
        })
        .collect();
    rune::render::write_png(
        &dir.join(format!("{file}.png")),
        (right - left) as u32,
        (bottom - top) as u32,
        &crop,
    )
    .unwrap();
}

#[test]
fn model_moment_the_smallest_window_keeps_its_actions_in_reach() {
    show(Example::Running, "small", &["now", "after_turn", "cancel"]);
}

#[test]
fn model_moment_picture_running() {
    show(
        Example::Running,
        "running",
        &["now", "after_turn", "cancel"],
    );
}
#[test]
fn model_moment_picture_waiting() {
    show(
        Example::Waiting,
        "waiting",
        &["now", "after_turn", "cancel"],
    );
}
#[test]
fn model_moment_picture_quick() {
    show(Example::Quick, "quick", &["now", "after_turn", "cancel"]);
}
#[test]
fn model_moment_picture_pending() {
    show(Example::Pending, "pending", &["now", "keep", "close"]);
}
#[test]
fn model_moment_picture_blocked() {
    show(Example::Blocked, "blocked", &["after_turn", "cancel"]);
}
#[test]
fn model_moment_picture_failed() {
    show(
        Example::Failed,
        "failed",
        &["try_again", "after_turn", "cancel"],
    );
}
