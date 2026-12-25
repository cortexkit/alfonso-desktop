//! Pictures of the Catalog's persona states for `crates/design-check`: the
//! two states on the Catalog itself with reference pictures (`private` and
//! `update`), at the reference pictures' three sizes and their scale, with
//! the box and words of every line of text the window draws.

use serde_json::json;

use crate::screen_tests::gpu::Pictures;
use crate::screen_tests::{settle, window_at_scale};

/// The reference window sizes, in points, and their scale.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
const SCALE: f32 = 2.;

/// Draws each state at each size into `$PERSONA_PICTURES/<state>-<width>`:
/// the picture as PNG, and as JSON the words and box, in points, of each
/// line of text, for a script to make design-check's frames from. Run by
/// hand, on a computer with a graphics device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_catalog_persona_state() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("PERSONA_PICTURES").expect("PERSONA_PICTURES names a folder"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let states: [crate::Scene; 2] = [
        ("private", super::persona_scenes::private),
        ("update", super::persona_scenes::update),
    ];
    for (width, height) in SIZES {
        let mut pictures = Pictures::sized((width * SCALE) as u32, (height * SCALE) as u32);
        for (state, scene) in states {
            let mut rt = window_at_scale((width, height), SCALE);
            rt.update(|s, _| scene(s));
            settle(&mut rt, 4);
            let rgba = pictures.capture(&mut rt);
            let name = format!("{state}-{width}");
            rune::render::write_png(
                &dir.join(format!("{name}.png")),
                (width * SCALE) as u32,
                (height * SCALE) as u32,
                &rgba,
            )
            .unwrap();
            let words: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|element| !element.exiting)
                .filter_map(|element| {
                    let text = element.text.clone()?;
                    let [x, y, w, h] = element.visible;
                    (w > 0. && h > 0.)
                        .then(|| json!({"text": text, "x": x, "y": y, "w": w, "h": h}))
                })
                .collect();
            std::fs::write(
                dir.join(format!("{name}.json")),
                serde_json::to_vec_pretty(&json!({
                    "width": width, "height": height, "scale": SCALE, "words": words,
                }))
                .unwrap(),
            )
            .unwrap();
        }
    }
}
