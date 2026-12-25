//! Settings scenes of a schedule setting, one for each state of its
//! control: Off, every day, every week, its own cron text, a time that
//! doesn't read, and long words where the setting's title and its text go.
//!
//! The module's schema is synthetic, written here: no module's published
//! samples mark a setting as a schedule yet. It has one setting marked
//! `"x-ck-kind": "schedule"`, and two text settings beside it that aren't
//! schedules, one unmarked and one with a kind this app doesn't know, which
//! keep the plain text box.

use alfonso_core::panes::settings::schedule::{Choice, Control};

use super::*;

pub(in crate::panes::settings) const MODULE: &str = "sample-schedule";
pub(in crate::panes::settings) const PATH: &str = "/dream_schedule";

#[derive(Clone, Copy)]
pub(in crate::panes::settings) enum Scene {
    Off,
    Daily,
    Weekly,
    Custom,
    /// Every day with a time that doesn't read typed over the saved one.
    BadTime,
    /// A long title, and a long custom schedule.
    Long,
}

/// The synthetic schema (see the module's words above).
pub(in crate::panes::settings) fn schema(long: bool) -> Schema {
    let title = if long {
        "Overnight memory consolidation and dream pass for every project on this computer"
    } else {
        "Dream schedule"
    };
    decode_schema(
        json!({"module_id": MODULE, "schema_digest": "synthetic-schedule", "schema": {
            "type": "object", "properties": {
                "dream_schedule": {
                    "type": "string", "title": title, "x-ck-kind": "schedule", "default": "",
                    "description": "When the memory pass runs on its own."
                },
                "label": {"type": "string", "title": "Label", "default": "nightly"},
                "window": {
                    "type": "string", "title": "Quiet hours", "x-ck-kind": "timetable",
                    "default": ""
                }
            }
        }})
        .to_string()
        .as_bytes(),
    )
    .unwrap()
}

pub(in crate::panes::settings) fn show(s: &mut App, scene: Scene) {
    open_story_module(s, MODULE, "Sample schedule");
    let saved = match scene {
        Scene::Off => "",
        Scene::Daily | Scene::BadTime => "30 2 * * *",
        Scene::Weekly => "0 4 * * 6",
        Scene::Custom => "*/30 1-5 * * 1-5",
        Scene::Long => "0,15,30,45 0-5,22-23 1-7,15-21 1-3,6-9,11 1-5",
    };
    sample::install(
        s,
        sample::with_user(
            schema(matches!(scene, Scene::Long)),
            json!({"dream_schedule": saved}),
        ),
    );
    if matches!(scene, Scene::BadTime) {
        let bad = Control {
            time: "25:00".into(),
            ..Control::of(saved).choose(Choice::Daily)
        };
        s.data
            .settings
            .draft_forms(&DraftKey::new(MODULE, Level::User))
            .unwrap()
            .type_schedule(PATH, bad);
    }
}
