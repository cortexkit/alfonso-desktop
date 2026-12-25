//! Settings scenes of number settings a module keeps in a unit: time
//! limits in milliseconds, a size in bytes and a share in percent, each
//! shown in the unit that writes it best.
//!
//! The module's schema is synthetic, written here in the shape of the
//! browser section of the Browser and Computer Use module's settings (the
//! browser an agent drives), whose time limits are kept in milliseconds:
//! no module's settings schema in `fixtures/` carries the `x-ck-kind` and
//! `x-ck-unit` display marks yet. The picture of how the section reads
//! without them draws the same schema with the marks taken out, so its
//! numbers show as plain numbers.

use super::*;

pub(in crate::panes::settings) const MODULE: &str = "sample-units";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::panes::settings) enum Scene {
    /// The section without the display marks: plain numbers.
    Plain,
    /// The section with them.
    Units,
    /// "90 s" typed into the time limit kept in milliseconds, before its box
    /// lets go of the keyboard. The keyboard is put in the box by the input
    /// script the picture is drawn with.
    Typing,
    /// "1.5 ms" typed into a time limit kept in whole milliseconds.
    Invalid,
}

/// The time limit [`Scene::Typing`] types into, kept in milliseconds up
/// to a day.
pub(in crate::panes::settings) const TYPING: &str = "/browser/browser_idle_timeout_ms";
/// The time limit [`Scene::Invalid`] types into, kept in whole
/// milliseconds.
pub(in crate::panes::settings) const INVALID: &str = "/browser/termination_grace_period_ms";

/// One time limit kept in milliseconds, with the display marks unless the
/// scene draws the section without them.
fn time_limit(marked: bool, title: &str, description: &str, maximum: u64) -> Value {
    let mut field = json!({
        "type": "integer", "title": title, "description": description,
        "minimum": 1, "maximum": maximum
    });
    if marked {
        field["x-ck-kind"] = json!("duration");
        field["x-ck-unit"] = json!("ms");
    }
    field
}

fn schema(marked: bool) -> Schema {
    let mark = |field: Value, kind: &str| {
        let mut field = field;
        if marked {
            field["x-ck-kind"] = json!(kind);
        }
        field
    };
    decode_schema(
        json!({"module_id": MODULE, "schema_digest": "synthetic-units", "schema": {
            "type": "object", "properties": {
                "browser": {
                    "type": "object", "title": "Fonso browser",
                    "properties": {
                        "mode": {
                            "type": "string", "title": "Fonso browser", "default": "off",
                            "description": "Find and verify the stable version of Google Chrome when a Fonso needs a browser.",
                            "oneOf": [
                                {"const": "automatic", "title": "Automatic"},
                                {"const": "off", "title": "Off"}
                            ]
                        },
                        "browser_idle_timeout_ms": time_limit(
                            marked,
                            "Close an unused browser after",
                            "How long the agent browser stays open without agent activity.",
                            86_400_000,
                        ),
                        "launch_handshake_deadline_ms": time_limit(
                            marked,
                            "Browser start time limit",
                            "How long the browser may take to start, including the system's first check of its signature.",
                            30_000,
                        ),
                        "termination_grace_period_ms": time_limit(
                            marked,
                            "Browser close time limit",
                            "How long the browser gets to close by itself.",
                            5_000,
                        ),
                        "page_cache_bytes": mark(json!({
                            "type": "integer", "title": "Page cache size",
                            "description": "How much the browser keeps of the pages it opened.",
                            "minimum": 0, "maximum": 1_073_741_824_u64
                        }), "bytes"),
                        "screenshot_quality": mark(json!({
                            "type": "integer", "title": "Screenshot quality",
                            "description": "How much detail a screenshot keeps for the agent.",
                            "minimum": 0, "maximum": 100
                        }), "percent")
                    }
                }
            }
        }})
        .to_string()
        .as_bytes(),
    )
    .unwrap()
}

pub(in crate::panes::settings) fn show(s: &mut App, scene: Scene) {
    open_story_module(s, MODULE, "Browser and Computer Use");
    sample::install(
        s,
        sample::with_user(
            schema(scene != Scene::Plain),
            json!({"browser": {
                "mode": "automatic",
                "browser_idle_timeout_ms": 600_000,
                "launch_handshake_deadline_ms": 10_000,
                "termination_grace_period_ms": 5_000,
                "page_cache_bytes": 67_108_864,
                "screenshot_quality": 40
            }}),
        ),
    );
    let (path, typed) = match scene {
        Scene::Typing => (TYPING, "90 s"),
        Scene::Invalid => (INVALID, "1.5 ms"),
        Scene::Plain | Scene::Units => return,
    };
    s.data
        .settings
        .draft_forms(&DraftKey::new(MODULE, Level::User))
        .unwrap()
        .type_value(path, typed);
}
