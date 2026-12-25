//! Pictures and part boxes of the Sessions list, in the form `crates/design-check`
//! compares, for comparison with reference pictures which aren't in this
//! repository: for each state drawn here, the rail's corner of the window as a
//! picture, and the boxes of its parts, named to match the reference measurements.
//! Written by hand, on a computer with a graphics device:
//!
//! `SESSIONS_DESIGN_OUT=<folder> cargo test --bin alfonso-desktop -- \
//!  --ignored comparison::design`
//!
//! writes `<folder>/sessions-rail/<state>.png` and `.json` for the states
//! `remote` (rows, the first selected), `sort` (the sort menu open over
//! them) and `empty` (no sessions). Then
//!
//! `cargo run -p alfonso-design-check -- --reference <frames> --native \
//!  <folder> --out <report>`
//!
//! compares them with the reference pictures, cropped and measured the same way.

use rune::render::write_png;
use serde_json::json;

use super::super::pictures::{SIZE, reference};
use super::*;
use crate::rail::panel::{FILTER_BUTTON, NEW_BUTTON, PANEL};

/// The board the states are filed under.
const BOARD: &str = "sessions-rail";

/// The part of the window each picture keeps, as x, y, width and height:
/// the rail's header and list, and, for the sort menu, the menu beside them.
const RAIL: [u32; 4] = [0, 40, 240, 196];
const RAIL_AND_MENU: [u32; 4] = [0, 40, 452, 196];

/// The boxes compared, each by the key of the element drawn for it.
const HEADER: [(&str, &str); 4] = [
    ("switch", "rail-list-switch"),
    ("sessions", SESSIONS),
    ("filter", FILTER_BUTTON),
    ("new", NEW_BUTTON),
];

/// The box of the element keyed `key`, within `crop`.
fn box_of(rt: &Runtime<App>, id: &str, key: &str, crop: [u32; 4]) -> serde_json::Value {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} drawn"));
    json!({
        "id": id,
        "x": f64::from(x) - f64::from(crop[0]),
        "y": f64::from(y) - f64::from(crop[1]),
        "w": f64::from(w),
        "h": f64::from(h),
    })
}

/// Writes window `rt` as state `state`: the picture of `crop`, and the
/// boxes of the header, and of the parts keyed in `parts`.
fn write_state(
    out: &std::path::Path,
    rt: &mut Runtime<App>,
    state: &str,
    crop: [u32; 4],
    parts: &[(&str, String)],
) {
    rt.pointer_leave();
    settle(rt, 6);
    let (width, height) = (SIZE.0 as u32, SIZE.1 as u32);
    let pixels = crate::screen_tests::gpu::Pictures::sized(width, height).capture(rt);
    let [left, top, wide, high] = crop;
    let mut kept = Vec::with_capacity((wide * high * 4) as usize);
    for y in top..top + high {
        let start = ((y * width + left) * 4) as usize;
        kept.extend_from_slice(&pixels[start..start + (wide * 4) as usize]);
    }
    let folder = out.join(BOARD);
    write_png(&folder.join(format!("{state}.png")), wide, high, &kept).unwrap();
    let boxes: Vec<_> = HEADER
        .iter()
        .map(|(id, key)| (*id, (*key).to_owned()))
        .chain(parts.iter().map(|(id, key)| (*id, key.clone())))
        .map(|(id, key)| box_of(rt, id, &key, crop))
        .collect();
    let frame = json!({
        "board": BOARD,
        "state": state,
        "width": wide,
        "height": high,
        "scale": 1,
        "boxes": boxes,
    });
    std::fs::write(
        folder.join(format!("{state}.json")),
        serde_json::to_vec_pretty(&frame).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "writes pictures for crates/design-check and needs an off-screen GPU"]
fn picture_the_sessions_rail_for_design_check() {
    let out = std::path::PathBuf::from(
        std::env::var_os("SESSIONS_DESIGN_OUT").expect("set SESSIONS_DESIGN_OUT"),
    );
    // The selected row's box is the row element's box.
    let selected = || vec![("row-0", key_of(A, "windows"))];
    let (mut rig, _, _) = reference();
    write_state(&out, &mut rig.rt, "remote", RAIL, &selected());
    drop(rig);

    let (mut rig, _, _) = reference();
    click_key(&mut rig.rt, FILTER_BUTTON);
    let mut parts = selected();
    parts.extend([
        ("menu", PANEL.to_owned()),
        ("menu-0", "rail-menu-0".to_owned()),
        ("menu-1", "rail-menu-1".to_owned()),
    ]);
    write_state(&out, &mut rig.rt, "sort", RAIL_AND_MENU, &parts);
    drop(rig);

    let mut rig = Rig::with_service_sized(SIZE);
    offer(&mut rig);
    press_switch(&mut rig, SESSIONS);
    rig.until("no sessions", |rig| {
        notice(&rig.rt).as_deref() == Some(crate::rail::sessions::EMPTY)
    });
    write_state(&out, &mut rig.rt, "empty", RAIL, &[]);
}
