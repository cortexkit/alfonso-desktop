//! Replay the look-only gestures that `script/try.sh` adds after scene setup.

use std::path::Path;

use alfonso_desktop::{state::App, test_support::settle};
use rune::Runtime;
use serde_json::Value;

const STEP: f64 = 1. / 60.;

pub(super) fn play(rt: &mut Runtime<App>, name: &str, size: (f32, f32)) {
    if name == "context-corner" {
        secondary(rt, size.0 - 15., size.1 - 40.);
        settle(rt, 8);
        return;
    }
    if !name.starts_with("context-")
        && !name.ends_with("-hover")
        && !name.starts_with("pane-cache-history-")
        && name != "ask-file-menu"
    {
        return;
    }
    let stem = name.strip_suffix("-long").unwrap_or(name);
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../script/input")
        .join(format!("{stem}.json"));
    let script = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => panic!("{name}: {e}"),
    };
    let events: Vec<Value> = serde_json::from_slice(&script).expect("scene input is JSON");
    let number = |event: &Value, key| event[key].as_f64().unwrap_or_default();
    let mut time = 0.;
    for event in events {
        let next = number(&event, "t");
        settle(rt, ((next - time).max(0.) / STEP).round() as usize);
        time = next;
        let gesture = event["type"].as_str().expect("scene input has a type");
        if gesture == "mark" {
            continue;
        }
        let point = if let Some(key) = event["key"].as_str() {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .map(|e| {
                    let [x, y, w, h] = e.rect;
                    (x + w / 2., y + h / 2.)
                })
        } else {
            Some((number(&event, "x") as f32, number(&event, "y") as f32))
        };
        let Some((x, y)) = point else { continue };
        match gesture {
            "move" => rt.pointer_move(x, y),
            "wheel" => rt.wheel(x, y, number(&event, "dy") as f32),
            "secondary-click" => secondary(rt, x, y),
            // The one selection scene double-clicks text; don't replay other
            // primary presses from scripts here.
            "double-click" if name == "context-ask-selection" => {
                for _ in 0..2 {
                    rt.pointer_down(x, y);
                    rt.pointer_up(x, y);
                }
            }
            _ => panic!("{name}: unsupported scene gesture {gesture}"),
        }
        rt.frame(STEP);
    }
    settle(rt, 8);
}

fn secondary(rt: &mut Runtime<App>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
}
