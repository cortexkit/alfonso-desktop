//! Settings scenes from Subconscious's dependency-hint samples: a group that
//! needs a module this computer lacks, a choice with one value that needs
//! one, a setting for another system shown only while a switch is on, and
//! a setting the module never shows.

use alfonso_core::wire::settings::{EditAction, decode_show};

use super::*;

pub(in crate::panes::settings) const MODULE: &str = "sample-setting-dependencies";

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!("../../../../fixtures/config-settings-v1/", $name))
    };
}

#[derive(Clone, Copy)]
pub(in crate::panes::settings) enum Scene {
    /// The page as the daemon reads it on Linux: the group greyed with its
    /// line, and the shortcut hidden while the switch that shows it is off.
    Unmet,
    /// The choice's menu open, its value that needs a module greyed.
    Menu,
    /// The switch turned on before approving: the shortcut shows, greyed
    /// as a setting for another system.
    Shown,
    /// The review of turning the switch on, which says it shows the
    /// shortcut.
    Review,
    /// The same settings on a computer where every need is met.
    Satisfied,
    /// Long words wherever a name goes, and a module the daemon names to
    /// install.
    Long,
}

pub(in crate::panes::settings) fn show(s: &mut App, scene: Scene) {
    open_story_module(s, MODULE, "Sample setting dependencies");
    let mut schema = decode_schema(sample!("schema-dependencies.reply.json")).unwrap();
    let reply: &[u8] = match scene {
        Scene::Satisfied => sample!("show-dependencies-satisfied.reply.json"),
        _ => sample!("show-dependencies.reply.json"),
    };
    let mut body: Value = serde_json::from_slice(reply).unwrap();
    if matches!(scene, Scene::Long) {
        let long = "an extraordinarily long name for a module that keeps the archive in step";
        for row in body["dependencies"].as_array_mut().unwrap() {
            row["provided_by"] = json!([{"module_id": "archive-keeper", "name": long}]);
        }
        for field in &mut schema.fields {
            field.title = Some(format!(
                "{} with a title long enough to need a second line on a narrow pane",
                alfonso_core::panes::settings::label_of(field)
            ));
            for child in &mut field.children {
                child.title = Some(format!(
                    "{} with a title long enough to need a second line",
                    alfonso_core::panes::settings::label_of(child)
                ));
            }
        }
    }
    let shown = decode_show(&serde_json::to_vec(&body).unwrap()).unwrap();
    sample::install(s, (schema, shown));
    let key = DraftKey::new(MODULE, Level::User);
    match scene {
        Scene::Unmet | Scene::Satisfied => {}
        Scene::Menu => {
            super::super::fields::scene_choice_menu(s, &key, "/mode");
        }
        Scene::Shown | Scene::Long => {
            s.data
                .settings
                .draft_forms(&key)
                .unwrap()
                .stage("/enabled", EditAction::Set(json!(true)));
        }
        Scene::Review => {
            s.data
                .settings
                .draft_forms(&key)
                .unwrap()
                .stage("/enabled", EditAction::Set(json!(true)));
            sample::show_review(s, &key, plan(), None);
        }
    }
}

/// The daemon's sample plan, changed to the one edit the scene makes:
/// turning the switch on, from its default.
fn plan() -> alfonso_core::wire::settings::PlanView {
    sample::everywhere_plan(
        MODULE,
        json!([sample::row(
            MODULE,
            "/enabled",
            (json!(false), "default"),
            (json!(true), "user")
        )]),
    )
}
