use alfonso_core::{
    appearance::{Accent, Theme},
    wire::{health::ModuleNames, shared_permissions_use::Answer},
};
use serde_json::{Value, json};

use super::App;
use crate::{
    panes::computers::{Storyboard, storyboard},
    source::Data,
};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-shared-permissions-paused", |s| {
        scene(s, false, false)
    }),
    ("computers-shared-permissions-app-only", |s| {
        scene(s, false, false);
        crate::source::verification_words::pictured(&mut s.data, "app_only");
    }),
    ("computers-shared-permissions-prompt", |s| {
        scene(s, false, false);
        crate::source::verification_words::pictured(&mut s.data, "prompt");
    }),
    ("computers-shared-permissions-allowed", |s| {
        scene(s, true, false)
    }),
    ("computers-shared-permissions-long", |s| {
        scene(s, true, true)
    }),
];

pub(super) fn catalog(data: &mut Data, supported: bool) {
    let operations = if supported {
        json!([{"name":"callosum.shared_permissions_use","kind":"mutate"}])
    } else {
        json!([])
    };
    let catalog = serde_json::from_value(json!({"generation":1,"modules":[{
        "module_id":"callosum", "ready":true, "control_ops":[], "confirm_operations":["callosum.shared_permissions_use"], "roles":[{"role":"management_surface", "operations":operations, "config_schema":{}, "observability":[], "identity_scope":[]}]
    }]})).unwrap();
    data.sign_ins_transport_epoch = Some(3);
    data.apply_module_names(ModuleNames::from_catalog(&catalog));
    crate::source::shared_permissions::observe(data);
}

pub(super) fn health(data: &mut Data, module: &str, code: &str, probe: u64) {
    // Keep the recorded health entry's shape and prose so only the structured
    // reason can make the card appear.
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/start-anew-v2/cases.json"
    ))
    .unwrap();
    let mut report = vectors["cases"][0]["health"].clone();
    report["causes"][0]["code"] = json!(code);
    report["module_id"] = json!(module);
    report["last_probe_ms"] = json!(probe);
    report["consecutive_failures"] = json!(0);
    data.apply_health_reports(Ok(serde_json::from_value(json!([report])).unwrap()));
    crate::source::shared_permissions::observe(data);
}

fn scene(s: &mut App, allowed: bool, long: bool) {
    s.pick_theme(Theme::Light);
    s.pick_accent(Accent::Ink);
    storyboard(
        s,
        if long {
            Storyboard::Narrow
        } else {
            Storyboard::Rest
        },
    );
    catalog(&mut s.data, true);
    health(&mut s.data, "callosum", "work_not_confirmed", 10);
    if allowed {
        let names = if long {
            vec![
                "JuniperFieldStationCommunicationsAndEarlyWarningPhoneInTheNorthernWorkshop".into(),
                "a very long name for Fern Laptop in the old account".into(),
            ]
        } else {
            vec!["Juniper Phone".into(), "Fern Laptop".into()]
        };
        let held = &mut s.data.shared_permissions;
        let review = held.review().unwrap();
        held.begin(review);
        held.answered(review, Ok(Answer::Allowed(names)), 11);
        health(&mut s.data, "callosum", "permissions_paused", 12);
    }
}
