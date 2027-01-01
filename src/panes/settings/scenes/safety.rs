//! The Safety level page's scenes, from the pinned `config.safety_levels`
//! and `config.safety_question` samples, with the samples' settings moved
//! where a scene needs them. Each draws the page as a Mac would word it;
//! the page itself words this computer's own check.

use std::collections::BTreeMap;

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::safety::{Answer, Planned, Read, Request, Safety};
use alfonso_core::wire::settings::safety::{
    SafetyLevel, decode_level_plans, decode_levels, decode_question,
};
use alfonso_core::wire::settings::{PlanView, Show, decode_plan, decode_show};
use serde_json::{Value, json};

use super::super::sample;
use crate::shown::Shown;
use crate::state::App;

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!("../../../../fixtures/config-settings-v1/", $name))
    };
}

pub(crate) const SAFETY_SCENES: &[crate::Scene] = &[
    ("settings-safety-custom", |s| custom(s, None)),
    ("settings-safety-custom-open", |s| {
        custom(s, Some(SafetyLevel::Open))
    }),
    ("settings-safety-custom-careful", |s| {
        custom(s, Some(SafetyLevel::Careful))
    }),
    ("settings-safety-custom-locked", |s| {
        custom(s, Some(SafetyLevel::Locked))
    }),
    ("settings-safety-all-careful", |s| {
        custom(s, Some(SafetyLevel::Careful));
        page(s, |page| page.same_open = true);
    }),
    ("settings-safety-matched", |s| matched(s, None)),
    ("settings-safety-matched-careful", |s| {
        matched(s, Some(SafetyLevel::Careful))
    }),
    ("settings-safety-never", |s| {
        matched(s, None);
        page(s, |page| page.never_open = true);
    }),
    ("settings-safety-waiting", |s| waiting(s, None)),
    ("settings-safety-declined", |s| {
        waiting(s, Some(Answer::Declined))
    }),
    ("settings-safety-partly", partly),
    ("settings-safety-left-out", |s| left_out(s, false)),
    ("settings-safety-only-refusals", |s| left_out(s, true)),
    ("settings-safety-changed", changed),
    ("settings-safety-old", |s| {
        open(s);
        read(s, Read::Old);
    }),
    ("settings-safety-long", long),
];

/// The settings this scene's computer differs from Balanced in: undoing an
/// update asks, routine actions ask even in the app (both as Careful or
/// Locked set them), and one sample module's setting nobody set.
fn custom_settings() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("daemon", "/confirm_update_undo", json!(true)),
        ("daemon", "/routine_actions", json!("prompt")),
        ("sample-reports", "/confirm", Value::Null),
    ]
}

/// The pinned reply with each `(module, path, value)` set to that value
/// now: the levels it is at and which way each level moves it follow, and
/// the reply names `matches` and `nearest` as given.
fn levels(settings: &[(&str, &str, Value)], matches: Option<&str>, nearest: Option<&str>) -> Value {
    let mut reply: Value =
        serde_json::from_slice(sample!("safety-levels-directions.reply.json")).unwrap();
    for entry in reply["entries"].as_array_mut().unwrap() {
        let Some((_, _, current)) = settings
            .iter()
            .find(|(module, path, _)| entry["module_id"] == *module && entry["path"] == *path)
        else {
            continue;
        };
        entry["current"] = current.clone();
        let at: Vec<usize> = SafetyLevel::ALL
            .iter()
            .enumerate()
            .filter(|(_, level)| entry["levels"][level.id()]["value"] == *current)
            .map(|(i, _)| i)
            .collect();
        entry["matched_levels"] = SafetyLevel::ALL
            .iter()
            .enumerate()
            .filter(|(i, _)| at.contains(i))
            .map(|(_, level)| json!(level.id()))
            .collect();
        for (i, level) in SafetyLevel::ALL.iter().enumerate() {
            if entry["levels"].get(level.id()).is_none() {
                continue;
            }
            let cell = &mut entry["levels"][level.id()];
            cell["direction"] = json!(if at.contains(&i) {
                "same"
            } else if current.is_null() || at.is_empty() {
                "unknown"
            } else if at.iter().all(|at| *at > i) {
                "loosens"
            } else {
                "tightens"
            });
        }
    }
    reply["matches"] = json!(matches);
    reply["nearest"] = json!(nearest);
    reply
}

fn open(s: &mut App) {
    sample::setup(s, Page::Safety);
    crate::source::settings_safety::enter(s);
}

fn page(s: &mut App, change: impl FnOnce(&mut Safety)) {
    Shown::apply(&mut s.data.settings_safety, |inbox| {
        change(&mut inbox.page);
        true
    });
}

/// Answers the read the page is due, as a live read would.
fn read(s: &mut App, read: Read) {
    let question = decode_question(sample!("safety-question-defaults.reply.json")).unwrap();
    page(s, |page| {
        page.recheck();
        if let Some(Request::Read { serial }) = page.begin_read() {
            page.read_answered(serial, read, Some(question));
        }
    });
}

fn shown(s: &mut App, reply: Value, pick: Option<SafetyLevel>) {
    let levels = decode_levels(reply.to_string().as_bytes()).unwrap();
    read(s, Read::Levels(Box::new(levels)));
    if let Some(level) = pick {
        page(s, |page| {
            page.pick(level);
        });
    }
}

/// A computer at no level, closest to Balanced.
fn custom(s: &mut App, pick: Option<SafetyLevel>) {
    open(s);
    shown(s, levels(&custom_settings(), None, Some("balanced")), pick);
}

/// A computer at Balanced.
fn matched(s: &mut App, pick: Option<SafetyLevel>) {
    open(s);
    shown(s, levels(&[], Some("balanced"), None), pick);
}

pub(in crate::panes::settings) fn left_out_plans(only_refusals: bool) -> Vec<PlanView> {
    let sample: &[u8] = if only_refusals {
        include_bytes!(
            "../../../../fixtures/config-level-refusals-pretag/plan-level-all-stamped-only-refusals.json"
        )
    } else {
        include_bytes!(
            "../../../../fixtures/config-level-refusals-pretag/plan-level-all-stamped-partial-refusal.json"
        )
    };
    let recording: Value = serde_json::from_slice(sample).unwrap();
    decode_level_plans(&serde_json::to_vec(&recording["reply"]).unwrap()).unwrap()
}

fn left_out(s: &mut App, only_refusals: bool) {
    open(s);
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    let partial = left_out_plans(false);
    let good = partial.iter().find(|plan| plan.can_apply()).unwrap();
    let mut settings = vec![("sample-reports", "/confirm", json!(false))];
    settings.extend(good.fields.iter().map(|field| {
        let current = if only_refusals {
            &field.new
        } else {
            &field.old
        };
        (
            field.module_id.as_str(),
            field.path.as_str(),
            current.clone().unwrap(),
        )
    }));
    let (matches, nearest) = if only_refusals {
        (None, Some("locked"))
    } else {
        (Some("balanced"), None)
    };
    shown(
        s,
        levels(&settings, matches, nearest),
        Some(SafetyLevel::Locked),
    );
    let plans = if only_refusals {
        left_out_plans(true)
    } else {
        partial
    };
    page(s, |page| {
        page.describe(Some(true));
        let Some(Request::Review { serial, .. }) = page.begin_review() else {
            panic!("a picture needs a review to draw");
        };
        page.review_answered(serial, Planned::Plans(plans));
    });
}

/// One plan view making `fields`, each `(module, path, new value)`, from
/// the pinned Locked plan: sealed, or one of the plans an unsealed computer
/// makes per file.
fn plan(sealed: bool, at: usize, fields: &[(&str, &str, Value)]) -> PlanView {
    let body: Value = if sealed {
        serde_json::from_slice(sample!("plan-level-stamped.json")).unwrap()
    } else {
        serde_json::from_slice(sample!("plan-level-unstamped.json")).unwrap()
    };
    let mut view = body["reply"]["plans"][at].clone();
    view["plan"]["changeset"]["fields"] = fields
        .iter()
        .map(|(module, path, value)| {
            json!({"apply": "live", "module_id": module, "path": path,
                "new": {"kind": "value", "value": value}, "new_source": "user",
                "old": {"kind": "value", "value": null}, "old_source": "default",
                "project_id": null, "reasons": []})
        })
        .collect();
    decode_plan(
        json!({"op": "config.plan_level", "view": view})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// Presses Apply on `level` as the gate would let it through, and gives
/// the press's id. Nothing is sent: the scene answers each call itself.
fn press(s: &mut App, level: SafetyLevel) -> u64 {
    let mut id = 0;
    page(s, |page| {
        page.pick(level);
        let operation = page.operation().expect("the level changes something");
        if let Some(Request::Plan { press, .. }) = page.send_apply(&operation) {
            id = press;
        }
    });
    id
}

/// Open pressed on the computer closest to Balanced: this Mac's check is
/// open, or, with `answer`, it answered.
fn waiting(s: &mut App, answer: Option<Answer>) {
    custom(s, None);
    let id = press(s, SafetyLevel::Open);
    let plan = plan(
        true,
        0,
        &[
            ("daemon", "/confirm_update_undo", json!(false)),
            ("daemon", "/routine_actions", json!("no_prompt")),
            ("daemon", "/settings_changes", json!("no_prompt")),
        ],
    );
    let digest = plan.digest.clone();
    page(s, |page| {
        page.planned(id, Planned::Plans(vec![plan]));
        if let Some(answer) = answer {
            page.applied(id, &digest, answer);
        }
    });
}

/// Locked pressed on a computer that plans per settings file: the daemon's
/// file changed, and the sample modules' files didn't, one of them because
/// it changed while Locked was applying.
fn partly(s: &mut App) {
    custom(s, None);
    let id = press(s, SafetyLevel::Locked);
    let plans = vec![
        plan(
            false,
            0,
            &[
                ("daemon", "/confirm_module_control", json!(true)),
                ("daemon", "/dangerous_from_terminal", json!("refuse")),
                ("daemon", "/settings_changes", json!("prompt_always")),
            ],
        ),
        plan(false, 1, &[("sample-reports", "/confirm", json!(true))]),
        plan(false, 2, &[("sample-sync", "/confirm", json!(true))]),
    ];
    let digests: Vec<String> = plans.iter().map(|plan| plan.digest.clone()).collect();
    page(s, |page| {
        page.planned(id, Planned::Plans(plans));
        page.applied(id, &digests[0], Answer::Applied(0));
        page.applied(id, &digests[1], Answer::Changed);
    });
}

/// Careful applied just now on the computer that was closest to Balanced,
/// with its Undo.
fn changed(s: &mut App) {
    custom(s, None);
    let id = press(s, SafetyLevel::Careful);
    let plan = plan(
        true,
        0,
        &[
            ("daemon", "/routine_actions", json!("app_only")),
            ("daemon", "/settings_changes", json!("prompt_always")),
        ],
    );
    let digest = plan.digest.clone();
    let now = s.model.now;
    let kept: BTreeMap<String, Show> = [(
        "daemon".to_owned(),
        decode_show(
            json!({"op": "config.show", "module_id": "daemon", "stamped": true,
                "base_generation": 2, "effective": {}, "sources": {}, "layers": []})
            .to_string()
            .as_bytes(),
        )
        .unwrap(),
    )]
    .into();
    page(s, |page| {
        page.planned(id, Planned::Plans(vec![plan]));
        if let Some(Request::Shows { serial, .. }) =
            page.applied(id, &digest, Answer::Applied(0)).pop()
        {
            page.shown(serial, Ok(kept));
        }
        page.stamp(now);
    });
    let after = [
        ("daemon", "/confirm_update_undo", json!(true)),
        ("daemon", "/routine_actions", json!("app_only")),
        ("daemon", "/settings_changes", json!("prompt_always")),
        ("sample-reports", "/confirm", Value::Null),
    ];
    shown(s, levels(&after, Some("careful"), None), None);
}

/// Long words wherever a name or a sentence goes.
fn long(s: &mut App) {
    open(s);
    let mut reply = levels(&custom_settings(), None, Some("balanced"));
    for entry in reply["entries"].as_array_mut().unwrap() {
        if entry["module_id"] == "sample-reports" {
            entry["display_name"] = json!(
                "A module whose name goes on long enough to need the whole width of the card"
            );
            entry["levels"]["locked"]["line"] = json!(
                "Every report this module publishes waits for your approval first, \
                 including scheduled ones, ones another Fonso asked for, and ones that only \
                 repeat an earlier report word for word"
            );
        }
    }
    shown(s, reply, Some(SafetyLevel::Locked));
}
