//! Pictures for comparing a change to the review and the dialogs that share
//! its parts, by eye and by measure. Each scene that CAPTURE_SCENES names
//! (comma-separated) is drawn at 1280×800 and 980×640, at twice as many
//! pixels as points, once scrolled to the top of the dialog's body and once
//! to its end, into the folder CAPTURE names as
//! `<scene>-<width>-<top|end>.png`. Beside each picture, a `.json` lists every
//! element drawn in sight with its key, role, words, box and inset, in
//! points, so the left edges and the room between blocks can be measured.

use std::path::PathBuf;

use rune::render::write_png;
use serde_json::{Value, json};

use crate::screen_tests::{settle, window_at_scale};

const SIZES: [(f32, f32); 2] = [(1280., 800.), (980., 640.)];

#[test]
#[ignore = "writes PNGs and needs an off-screen GPU"]
fn capture_scenes() {
    const SCALE: f32 = 2.;
    let folder = PathBuf::from(std::env::var_os("CAPTURE").expect("set CAPTURE"));
    let names = std::env::var("CAPTURE_SCENES").expect("set CAPTURE_SCENES");
    std::fs::create_dir_all(&folder).unwrap();
    for name in names
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let (_, scene) = crate::scene_table::picture_scenes()
            .iter()
            .find(|(key, _)| *key == name)
            .unwrap_or_else(|| panic!("there is no scene {name}"));
        for (width, height) in SIZES {
            for end in [false, true] {
                let mut rt = window_at_scale((width, height), SCALE);
                rt.update(|s, _| scene(s));
                settle(&mut rt, 3);
                if end {
                    rt.update(|_, tx| tx.scroll_page("dialog-content", 100_000));
                    settle(&mut rt, 3);
                }
                let (pixels_w, pixels_h) = (
                    (width * SCALE).round() as u32,
                    (height * SCALE).round() as u32,
                );
                let pixels =
                    crate::screen_tests::gpu::Pictures::sized(pixels_w, pixels_h).capture(&mut rt);
                let stem = format!(
                    "{name}-{}-{}",
                    width.round() as u32,
                    if end { "end" } else { "top" }
                );
                write_png(
                    &folder.join(format!("{stem}.png")),
                    pixels_w,
                    pixels_h,
                    &pixels,
                )
                .unwrap();
                let elements: Vec<Value> = rt
                    .elements()
                    .into_iter()
                    .filter(|e| !e.exiting && e.visible[2] > 0.5 && e.visible[3] > 0.5)
                    .map(|e| {
                        json!({
                            "path": e.path,
                            "key": e.key,
                            "role": e.role,
                            "text": e.text,
                            "label": e.label,
                            "rect": e.rect,
                            "visible": e.visible,
                            "inset": e.inset,
                            "border": e.border_color.is_some(),
                        })
                    })
                    .collect();
                std::fs::write(
                    folder.join(format!("{stem}.json")),
                    serde_json::to_vec_pretty(&json!({
                        "scene": name, "width": width, "height": height,
                        "end": end, "elements": elements,
                    }))
                    .unwrap(),
                )
                .unwrap();
            }
        }
    }
}
