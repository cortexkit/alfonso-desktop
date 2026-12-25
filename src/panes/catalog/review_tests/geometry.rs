//! Pictures of each plugin permission state that has reference pictures at
//! their three sizes, with the boxes `crates/design-check` compares with
//! the reference pictures, which aren't in the repository: the dialog, the
//! read-only warning the reference pictures leave out, the first group of
//! permissions or actions and its note, the line on Fonso access, the
//! service's card, the rows to connect, the foot, and each row of the first
//! group (`row-0`, `row-1`, ...). PERMISSIONS_CAPTURE names a folder; each
//! state is written to `permissions-<window width>/<state>.png` and `.json`
//! under it, at twice as many pixels as points, as the reference pictures
//! are; `extra/` holds pictures of Slack's list at its top and its end and
//! of long words, for looking at.

use std::path::PathBuf;

use rune::render::write_png;
use serde_json::{Value, json};

use super::super::review_scenes::SIZES;
use super::super::review_scenes::permissions::{self as samples, STATES};
use crate::screen_tests::{settle, window_at_scale};

/// The published example each reference state is drawn from.
fn sample(state: &str) -> &'static str {
    match state {
        "first-install" => samples::FIRST_INSTALL,
        "widened" => samples::WIDENED,
        "narrowed" => samples::NARROWED,
        "dropped" => samples::DROPPED,
        "connector-dropped" => samples::CONNECTOR_DROPPED,
        "action-removed" => samples::ACTION_REMOVED,
        "update-action-rows" => samples::ACTION_ROWS,
        "update-action-rows-keeps-access" => samples::ACTION_ROWS_KEPT,
        other => panic!("no approved state {other}"),
    }
}

#[test]
#[ignore = "writes PNGs and needs an off-screen GPU"]
fn capture_permission_states() {
    const SCALE: f32 = 2.;
    let folder =
        PathBuf::from(std::env::var_os("PERMISSIONS_CAPTURE").expect("set PERMISSIONS_CAPTURE"));
    for (state, _) in STATES {
        let sample = sample(state);
        let fact = samples::fact(sample);
        let key = format!(
            "{}@{}",
            fact["package"].as_str().unwrap(),
            fact["version"].as_str().unwrap()
        );
        for (width, height) in SIZES {
            let mut rt = window_at_scale((width, height), SCALE);
            rt.update(move |s, _| samples::show(s, sample));
            settle(&mut rt, 3);
            let (pixels_w, pixels_h) = (
                (width * SCALE).round() as u32,
                (height * SCALE).round() as u32,
            );
            let pixels =
                crate::screen_tests::gpu::Pictures::sized(pixels_w, pixels_h).capture(&mut rt);
            let board = folder.join(format!("permissions-{}", width.round() as u32));
            std::fs::create_dir_all(&board).unwrap();
            write_png(
                &board.join(format!("{state}.png")),
                pixels_w,
                pixels_h,
                &pixels,
            )
            .unwrap();
            let callout = rt
                .elements()
                .into_iter()
                .find(|e| {
                    !e.exiting
                        && e.key
                            .as_deref()
                            .is_some_and(|key| key.starts_with("catalog-review-callout-"))
                })
                .and_then(|e| e.key);
            let parts = [
                ("dialog", Some(crate::dialog::SURFACE.to_owned())),
                ("callout", callout),
                ("access", Some(format!("catalog-review-access-{key}-0"))),
                ("note", Some(format!("catalog-review-access-note-{key}-0"))),
                ("fonso", Some(format!("catalog-review-fonso-access-{key}"))),
                ("service", Some(format!("catalog-review-plugin-{key}"))),
                ("connect", Some("connect-section".to_owned())),
                ("foot", Some(crate::dialog::FOOT.to_owned())),
            ];
            // What shows of each part: a part the dialog's body has scrolled out of
            // sight, as the reference pictures cut it too, is left out.
            let elements = rt.elements();
            let rows = (0..)
                .map(|index| {
                    (
                        format!("row-{index}"),
                        format!("catalog-review-access-{key}-0-row-{index}"),
                    )
                })
                .take_while(|(_, row)| elements.iter().any(|e| e.key.as_deref() == Some(row)));
            let parts: Vec<(String, Option<String>)> = parts
                .into_iter()
                .map(|(id, key)| (id.to_owned(), key))
                .chain(rows.map(|(id, key)| (id, Some(key))))
                .collect();
            let boxes: Vec<Value> = parts
                .into_iter()
                .filter_map(|(id, key)| {
                    let key = key?;
                    let e = elements
                        .iter()
                        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))?;
                    let [x, y, w, h] = e.visible;
                    (w > 0.5 && h > 0.5)
                        .then(|| json!({"id": id, "x": x, "y": y, "w": w, "h": h, "text": false}))
                })
                .collect();
            let frame = json!({
                "board": format!("permissions-{}", width.round() as u32),
                "state": state, "width": width, "height": height, "scale": SCALE,
                "boxes": boxes,
            });
            std::fs::write(
                board.join(format!("{state}.json")),
                serde_json::to_vec_pretty(&frame).unwrap(),
            )
            .unwrap();
        }
    }
    // Pictures only, for looking at: Slack's long list at its top and at
    // its end, and long words in every place a name or a scope goes.
    let extra = folder.join("extra");
    std::fs::create_dir_all(&extra).unwrap();
    type Show = fn(&mut crate::state::App);
    let looks: [(&str, Show, bool); 3] = [
        ("slack", |s| samples::show(s, samples::SLACK), false),
        ("slack-end", |s| samples::show(s, samples::SLACK), true),
        ("long", samples::lengthened, false),
    ];
    for (name, show, end) in looks {
        for (width, height) in SIZES {
            let mut rt = window_at_scale((width, height), SCALE);
            rt.update(move |s, _| show(s));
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
            write_png(
                &extra.join(format!("{name}-{}.png", width.round() as u32)),
                pixels_w,
                pixels_h,
                &pixels,
            )
            .unwrap();
        }
    }
}
