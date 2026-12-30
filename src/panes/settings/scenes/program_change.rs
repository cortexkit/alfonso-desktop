use alfonso_core::wire::settings::decode_plan;
use serde_json::Value;

use crate::state::App;

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../fixtures/config-plan-programs-v1-pretag/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

pub(in crate::panes::settings) fn recording(name: &str) -> Value {
    let bytes = match name {
        "added" | "incomplete" => sample!("added"),
        "path-changed" => sample!("path-changed"),
        "file-changed" => sample!("file-changed"),
        "options-changed" => sample!("options-changed"),
        "removed" => sample!("removed"),
        "two-at-once" => sample!("two-at-once"),
        "reserved-capabilities-changed" => sample!("reserved-capabilities-changed"),
        "switched-off" => sample!("switched-off"),
        "release-replaced-by-hand" => sample!("release-replaced-by-hand"),
        "apply-after-file-changed" => sample!("apply-after-file-changed"),
        _ => panic!("no program review recording for {name}"),
    };
    let mut reply: Value = serde_json::from_slice(bytes).expect("program review recording");
    if name == "incomplete" {
        reply["view"]["plan"]["changeset"]["launch_manifests"]["my-weather"]["future"] =
            true.into();
    }
    reply
}

pub(super) fn show(s: &mut App, name: &str) {
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    s.show_view_keyed("Settings");
    s.windows.scene_mut().panes.settings.page = super::super::Page::Approval;
    let plan = decode_plan(recording(name).to_string().as_bytes()).expect("program review plan");
    super::file_change::install_plan(s, plan);
    super::super::file_change::open(s, &mut rune::Tx::default());
}
