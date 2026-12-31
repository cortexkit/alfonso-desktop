use alfonso_core::{
    appearance::{Accent, Theme},
    wire::start_anew::decode,
};
use serde_json::{Value, json};

use super::{App, Dialog, Question};
use crate::{source::Data, views::Component};

pub(crate) const CARD: crate::Scene = ("computers-start-anew", |s| scene(s, Stage::Card));
pub(crate) const QUESTION: crate::Scene = ("computers-start-anew-question", |s| {
    scene(s, Stage::Question)
});
pub(crate) const QUESTION_APP_ONLY: crate::Scene = ("computers-start-anew-app-only", |s| {
    scene(s, Stage::Question);
    crate::source::verification_words::pictured(&mut s.data, "app_only");
});
pub(crate) const QUESTION_PROMPT: crate::Scene = ("computers-start-anew-prompt", |s| {
    scene(s, Stage::Question);
    crate::source::verification_words::pictured(&mut s.data, "prompt");
});
pub(crate) const AFTER: crate::Scene = ("computers-start-anew-after", |s| scene(s, Stage::After));

enum Stage {
    Card,
    Question,
    After,
}

pub(super) fn catalog(data: &mut Data, supported: bool) {
    let operations = if supported {
        json!([{"name":"callosum.start_anew","kind":"mutate"}])
    } else {
        json!([])
    };
    let catalog = serde_json::from_value(json!({"generation":1,"modules":[{
        "module_id":"callosum", "ready":true, "control_ops":[], "confirm_operations":["callosum.start_anew"], "roles":[{"role":"management_surface", "operations":operations, "config_schema":{}, "observability":[], "identity_scope":[]}]
    }]})).unwrap();
    data.sign_ins_transport_epoch = Some(3);
    data.apply_module_names(alfonso_core::wire::health::ModuleNames::from_catalog(
        &catalog,
    ));
    crate::source::start_anew::observe(data);
}

pub(super) fn health(data: &mut Data, case: &str) {
    let (sample, probed) = match case {
        "missing" => (recording("starting_anew")["health"].clone(), 10),
        "another" => (
            recording("starting_anew_other_identity")["health"].clone(),
            20,
        ),
        "starting" => (
            json!({"status":"degraded", "startup_stage":"start_anew"}),
            30,
        ),
        "ready" => (recording("not_needed")["health"].clone(), 40),
        _ => panic!("unknown health sample: {case}"),
    };
    data.apply_health(Ok(serde_json::from_value(json!([{
        "module_id":"callosum", "status":sample["status"], "summary":sample["summary"],
        "metrics":{"identity_error":sample["identity_error"], "startup_stage":sample["startup_stage"]},
        "consecutive_failures":0, "last_probe_ms":probed
    }])).unwrap()));
    crate::source::start_anew::observe(data);
}

pub(super) fn recording(id: &str) -> Value {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/start-anew-v2/cases.json"
    ))
    .unwrap();
    vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap()
        .clone()
}

pub(super) fn unreadable(data: &mut Data) {
    *data.computers = Default::default();
    data.computers
        .apply_read(Err("Your computers couldn’t be read.".into()));
}

fn scene(s: &mut App, stage: Stage) {
    s.pick_theme(Theme::Light);
    s.pick_accent(Accent::Ink);
    s.show_view_keyed("Computers");
    unreadable(&mut s.data);
    catalog(&mut s.data, true);
    health(&mut s.data, "missing");
    let review = s.data.start_anew.review().unwrap();
    let window = s.windows.first_id();
    match stage {
        Stage::Card => {}
        Stage::Question => {
            let pane = s
                .shown_panes(window)
                .into_iter()
                .find(|(_, kind)| *kind == Component::Computers)
                .unwrap()
                .0;
            s.open_over_page(window, Dialog::Of(Box::new(Question { review, pane })));
        }
        Stage::After => {
            let mut answer = recording("starting_anew")["reply"].clone();
            if let Some(home) = dirs::home_dir() {
                answer["kept_in"] = json!(home.join("Connected Devices").join("before-2026-12-30"));
            }
            let answer = decode(&serde_json::to_vec(&answer).unwrap());
            s.data.start_anew.begin(review);
            s.data.start_anew.answered(review, answer, 11);
            health(&mut s.data, "starting");
        }
    }
}
