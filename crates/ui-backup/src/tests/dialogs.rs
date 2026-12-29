//! How the place's two dialogs close, and the cells its state has.

use super::*;
use alfonso_desktop::dialog::{CLOSE_BUTTON, SURFACE};

/// The person changed nothing in either, so neither asks before it goes. The
/// card for another computer stays when that computer goes, and says so.
#[test]
fn backup_dialogs_close_by_escape_by_the_cross_and_by_a_click_beside_them() {
    let ways: [fn(&mut Runtime<App>); 3] = [
        |rt| {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
        },
        |rt| {
            let cross = rect_of(rt, CLOSE_BUTTON).expect("the head has its cross");
            click(rt, cross);
        },
        |rt| {
            let surface = rect_of(rt, SURFACE).unwrap();
            click(rt, [surface[0] / 2., surface[1], 1., 1.]);
        },
    ];
    for close in ways {
        for open in [
            |s: &mut App| scenes::story(s, "restore"),
            |s: &mut App| scenes::setup::show(s, "other-dialog"),
        ] {
            let mut rt = window_of((1400., 900.));
            rt.update(move |s, _| open(s));
            settle(&mut rt, 3);
            assert!(rect_of(&rt, SURFACE).is_some(), "the dialog is drawn");
            close(&mut rt);
            settle(&mut rt, 3);
            assert!(rt.state.windows.first().dialog.is_none());
        }
    }

    let mut rt = window_of((1400., 900.));
    rt.update(|s, tx| {
        scenes::setup::show(s, "other-dialog");
        s.data.backup.peers.clear();
        alfonso_desktop::dialog::close_if_away(s, tx);
    });
    settle(&mut rt, 3);
    assert!(shows_the_setup_dialog(&rt));
}

#[test]
fn backup_state_in_a_window_is_all_in_cells() {
    let state = State::default();
    let cells = state.cell_versions(false).into_iter().map(|cell| cell.name);
    assert_eq!(
        cells.collect::<Vec<_>>(),
        names_in("State", include_str!("../lib.rs"))
    );
}
