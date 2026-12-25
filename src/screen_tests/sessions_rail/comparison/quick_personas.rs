//! Writes pictures and part boxes of the ways into a quick session, in the form
//! `crates/design-check` compares, for comparing with reference pictures which
//! aren't in this repository: for each state and width, the whole window as a
//! picture at scale 1 and the boxes of its parts, named as
//! `crates/design-check/stage_quick_personas.py` stages them. Written by hand, on a
//! computer with a graphics device:
//!
//! `QUICK_PERSONAS_DESIGN_OUT=<folder> cargo test --bin alfonso-desktop -- \
//!  --ignored capture_quick_personas`
//!
//! writes `<folder>/quick-personas/<state>-<width>.png` and `.json` for the states
//! `open` (the New menu open over the Fonsos, offering a quick session) and `empty`
//! (the area saying there are no quick sessions), at 980, 1280 and 1728 points
//! wide; and, for looking at, two further states: `commands` (the command list as
//! it opens over a page) and `commands-session` (the same with "session" typed).
//! Then
//!
//! `cargo run -p alfonso-design-check -- --reference <staged> --native \
//!  <folder> --out <report> --board quick-personas --state open-1280 ...`
//!
//! compares them with the staged reference measurements.

use rune::render::write_png;
use serde_json::json;

use super::*;
use crate::rail::panel::{NEW_BUTTON, PANEL};
use crate::rail::quick_area::{COLUMN, NEW};
use crate::rail::sessions::EMPTY;
use crate::screen_tests::sessions_rail::hands::{COMMAND, tap, tap_with};
use crate::shown::Shown;
use crate::source::quick_sessions::area::Area;
use crate::source::quick_sessions::readiness::entry_ready;
use crate::source::quick_sessions::tests::key;
use crate::state::FIRST;
use alfonso_core::panes::quick_sessions::ScopeStatus;

/// The board the states are filed under.
pub(super) const BOARD: &str = "quick-personas";
/// The window sizes drawn.
pub(super) const SIZES: [(u32, u32); 3] = [(980, 640), (1280, 800), (1728, 1080)];

/// Runs `draw` on a window of `size` showing the design sample's own page
/// and Fonsos, with quick sessions ready through a paired recording only.
///
/// The window first reads, over its live connection, this computer's stand-in
/// daemon and paired computer A, neither with a session, and A's recording link is
/// registered as ready. Then the connection is taken out of the app and kept here
/// while `draw` runs, with the app's polls off: the window draws the sample as the
/// reference states have it, and readiness still holds, because a paired computer's
/// readiness rests on its link and on the directory already read, not on this
/// computer's connection.
fn on_the_sample(size: (u32, u32), draw: impl FnOnce(&mut Rig)) {
    let mut rig = Rig::with_service_sized((size.0 as f32, size.1 as f32));
    offer(&mut rig);
    press_switch(&mut rig, SESSIONS);
    let a = rig.pair("fa", A);
    rig.until("this computer and A read, with no session", |rig| {
        rig.status(1, HERE) == Some(ScopeStatus::Complete)
            && rig.status(1, A) == Some(ScopeStatus::Complete)
            && notice(&rig.rt).as_deref() == Some(EMPTY)
    });
    rig.ready_paired(A, &a);
    rig.until("the list notes a ready computer", |rig| {
        rig.rail(1).is_some_and(|rail| rail.ready)
    });
    // Polls stay off while the sample is drawn: without a connection, the
    // next poll would forget the directory read over it, which names this
    // computer, and with it the proof that A is a computer apart from it.
    // The connection's reads replaced the sample's model with what this
    // computer's stand-in gave; the window shows the sample again, as it
    // does before any connection.
    let mut live = None;
    rig.rt.update(|s, _| {
        live = s.live.take();
        s.test_layout_only = true;
        *s.model = alfonso_core::model::Model::sample(s.model.now);
    });
    settle(&mut rig.rt, 4);
    let s = &rig.rt.state;
    assert!(
        entry_ready(s, FIRST),
        "A is still ready: bound {}, this computer {:?}, link ready {}, paired {}",
        rig.host().binding(&key(A)).is_some(),
        Shown::peek(&s.data.project_computers).this_computer(),
        matches!(
            s.data.links.link_for("fa"),
            alfonso_core::wire::bindings::LinkAnswer::Ready(_)
        ),
        s.data.links.paired_entries().len(),
    );
    draw(&mut rig);
    rig.rt.update(|s, _| {
        s.test_layout_only = false;
        *s.live = live;
    });
}

/// Writes window `rt`, `size` points, as state `state`: its picture and the boxes
/// of the elements keyed in `boxes`, each under its `id`.
pub(super) fn write_state(
    out: &std::path::Path,
    rt: &mut Runtime<App>,
    state: &str,
    size: (u32, u32),
    boxes: &[(&str, &str)],
) {
    rt.pointer_leave();
    settle(rt, 6);
    let (width, height) = size;
    let boxes: Vec<_> = boxes
        .iter()
        .map(|(id, key)| {
            let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} drawn"));
            json!({"id": id, "x": x, "y": y, "w": w, "h": h})
        })
        .collect();
    let frame = json!({
        "board": BOARD, "state": state, "width": width, "height": height,
        "scale": 1, "boxes": boxes,
    });
    let folder = out.join(BOARD);
    std::fs::create_dir_all(&folder).unwrap();
    let pixels = crate::screen_tests::gpu::Pictures::sized(width, height).capture(rt);
    write_png(&folder.join(format!("{state}.png")), width, height, &pixels).unwrap();
    std::fs::write(
        folder.join(format!("{state}.json")),
        serde_json::to_vec_pretty(&frame).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "writes quick-personas comparison pictures and needs an off-screen GPU"]
fn capture_quick_personas_entry_points() {
    let out = std::path::PathBuf::from(
        std::env::var_os("QUICK_PERSONAS_DESIGN_OUT").expect("set QUICK_PERSONAS_DESIGN_OUT"),
    );
    for size in SIZES {
        // The New menu over the Fonsos, offering a quick session.
        on_the_sample(size, |rig| {
            press_switch(rig, FONSOS);
            click_key(&mut rig.rt, NEW_BUTTON);
            write_state(
                &out,
                &mut rig.rt,
                &format!("open-{}", size.0),
                size,
                &[(".tools#0", "rail-tools"), (".panel#0", PANEL)],
            );
        });

        for (state, typed) in [("commands", ""), ("commands-session", "session")] {
            on_the_sample(size, |rig| {
                press_switch(rig, FONSOS);
                tap_with(&mut rig.rt, Key::Command('k'), COMMAND);
                if !typed.is_empty() {
                    tap(&mut rig.rt, Key::Text(typed.into()));
                }
                let state = format!("{state}-{}", size.0);
                write_state(&out, &mut rig.rt, &state, size, &[]);
            });
        }

        // An area with nothing in it over a list with no sessions, which no
        // press reaches yet.
        on_the_sample(size, |rig| {
            rig.rt.update(|s, tx| {
                let page = Shown::peek(&s.windows.first().pages).shown.clone();
                s.windows.first_mut().quick_sessions.area = Some(Area::over(&page));
                tx.blur();
            });
            settle(&mut rig.rt, 2);
            // The panel's sentence names a Fonso, as the list label does.
            assert!(
                rig.rt.elements().into_iter().any(|e| e.text.as_deref()
                    == Some(
                        "Choose an approved project folder and send a message to start a chat without hiring a Fonso."
                    )),
                "the panel's sentence"
            );
            write_state(
                &out,
                &mut rig.rt,
                &format!("empty-{}", size.0),
                size,
                &[
                    (".tools#0", "rail-tools"),
                    (".maincol#0", COLUMN),
                    (".flat#0", NEW),
                ],
            );
        });
    }
}
