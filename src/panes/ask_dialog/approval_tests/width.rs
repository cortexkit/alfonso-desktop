//! The approval sheet's own width: its edges and the width keys widen it and
//! what it shows, the ask dialog's layout file keeps it across a restart, and
//! an ordinary ask keeps a width of its own.

use std::path::Path;

use rune::Env;

use super::*;
use crate::panes::ask_dialog::photo_tests::Folder;
use crate::state::Options;
use crate::{AskScene, ask_scene};

const SOURCE: &str = "approval-source-scroll";
const FACT: &str = "ask-fact-0";

/// How wide the element `key` is drawn.
fn wide(rt: &Runtime<App>, key: &str) -> f32 {
    rect_of(rt, key).unwrap_or_else(|| panic!("{key} not drawn"))[2]
}

/// A fresh window on the design sample whose layout files live in `config`,
/// as the app starts with its configuration folder, with the flow approval
/// open, its details and its source unfolded.
fn flow_window(config: &Path) -> Runtime<App> {
    let config = config.to_path_buf();
    let mut rt = crate::app()
        .init(move || {
            let options = Options {
                sample: true,
                ..Options::default()
            };
            App::with_config(options, Some(&config), false)
        })
        .headless_runtime((1728., 1080.), Env::new(false, 1.));
    rt.frame(0.);
    rt.update(|s, _| {
        let id = approval_sample(s, ApprovalScene::Flow);
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
        picture_approval_folds(s, crate::state::FIRST, true, false);
    });
    for _ in 0..20 {
        if rect_of(&rt, SOURCE).is_some() && rect_of(&rt, FACT).is_some() {
            break;
        }
        rt.frame(0.);
    }
    assert!(
        rect_of(&rt, SOURCE).is_some(),
        "the flow's source never showed"
    );
    rt
}

fn drag_right_edge(rt: &mut Runtime<App>, dx: f32) {
    let [x, y, w, h] = rect_of(rt, "ask-edge-right").expect("the approval sheet has no right edge");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + dx, y);
    rt.frame(0.);
    rt.pointer_up(x + dx, y);
    settle(rt, 2);
}

fn shortcut(rt: &mut Runtime<App>, key: char) {
    rt.key(KeyEvent {
        key: Key::Command(key),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(rt, 2);
}

fn saved(config: &Path) -> AskLayout {
    let bytes = std::fs::read(config.join(rules::LAYOUT_FILE)).expect("the layout was saved");
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn the_approval_sheet_widens_by_its_edge_and_keys_keeps_its_width_and_leaves_the_asks_own() {
    let config = Folder::new();
    let mut rt = flow_window(&config.0);
    let sheet = wide(&rt, SURFACE);
    let source = wide(&rt, SOURCE);
    let fact = wide(&rt, FACT);
    let foot = wide(&rt, "approval-foot");

    drag_right_edge(&mut rt, 100.);
    assert_eq!(wide(&rt, SURFACE), sheet + 200., "the drag left the sheet");
    assert_eq!(
        wide(&rt, SOURCE),
        source + 200.,
        "the source kept its width"
    );
    assert_eq!(wide(&rt, FACT), fact + 200., "the details kept their width");
    assert_eq!(
        wide(&rt, "approval-foot"),
        foot + 200.,
        "the answers kept their width"
    );
    let after_drag = saved(&config.0);
    assert_eq!(after_drag.approval, Some(sheet + 200.));
    assert_eq!(after_drag.width, None, "the sheet's drag widened the ask");

    shortcut(&mut rt, '=');
    let chosen = sheet + 200. + rules::WIDTH_STEP;
    assert_eq!(wide(&rt, SURFACE), chosen, "the width key left the sheet");
    assert_eq!(wide(&rt, SOURCE), source + chosen - sheet);
    assert_eq!(saved(&config.0).approval, Some(chosen));

    let mut again = flow_window(&config.0);
    assert_eq!(wide(&again, SURFACE), chosen, "a restart lost the width");
    assert_eq!(wide(&again, SOURCE), source + chosen - sheet);

    let id = opened(&again).id.clone();
    again.update(|s, _| {
        s.close_dialog(crate::state::FIRST);
        ask_scene(s, AskScene::Plain);
    });
    settle(&mut again, 3);
    assert!(!opened(&again).is_approval(), "no ordinary ask open");
    assert_eq!(
        wide(&again, SURFACE),
        rules::WIDTH,
        "the approval's width reached an ordinary ask"
    );
    shortcut(&mut again, '=');
    assert_eq!(wide(&again, SURFACE), rules::WIDTH + rules::WIDTH_STEP);
    shortcut(&mut again, '0');
    assert_eq!(wide(&again, SURFACE), rules::WIDTH);
    assert_eq!(
        saved(&config.0).approval,
        Some(chosen),
        "the ask's reset forgot the approval's width"
    );

    again.update(move |s, _| {
        s.close_dialog(crate::state::FIRST);
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
    });
    settle(&mut again, 3);
    assert_eq!(
        wide(&again, SURFACE),
        chosen,
        "the ask's keys moved the sheet"
    );
    shortcut(&mut again, '0');
    assert_eq!(
        wide(&again, SURFACE),
        sheet,
        "the reset kept the wide sheet"
    );
    assert_eq!(saved(&config.0).approval, None);
}
