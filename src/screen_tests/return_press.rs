//! A dialog's × and the presses meant for another control. That Return does what
//! Space does on every control is checked over the scenes of every area, in
//! `crates/program`.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::{settle, window_of};
use crate::scene_table::picture_scenes;
use crate::state::App;

const SIZE: (f32, f32) = (1280., 800.);

fn window(show: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.set_system_reduced_motion(true);
    rt.update(move |s, _| show(s));
    settle(&mut rt, 4);
    rt
}

/// A dialog's × gets the keyboard when the button being pressed turns off. It
/// ignores Return and Space after a press of another control there, however
/// often and however late they come, until a key moves the keyboard, and for
/// as long as its ring doesn't show. After the press that opened the dialog
/// it ignores them for half a second.
#[test]
fn a_dialogs_cross_ignores_a_press_meant_for_another_control() {
    use crate::dialog::CLOSE_BUTTON;

    fn press(rt: &mut Runtime<App>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt, 4);
    }
    fn stand(rt: &mut Runtime<App>, on: &str, ring: bool) {
        let on = on.to_owned();
        rt.update(move |_, tx| tx.focus(on, ring));
        settle(rt, 2);
    }
    let shown = |rt: &Runtime<App>| rt.state.windows.first().dialog.is_some();
    let &(_, show) = picture_scenes()
        .iter()
        .find(|(name, _)| *name == "stop-all-dialog")
        .expect("Stop everything has a scene");
    // Held to act, so a tap of it changes nothing.
    let other = crate::dialog::stop_everything::BUTTON;
    for second in [Key::Enter, Key::Text(" ".into())] {
        let mut rt = window(show);
        stand(&mut rt, other, true);
        press(&mut rt, Key::Enter);
        for _ in 0..2 {
            stand(&mut rt, CLOSE_BUTTON, true);
            press(&mut rt, second.clone());
            assert!(shown(&rt), "a press meant for the button closed the dialog");
            rt.frame(5.);
        }

        // The press opened this dialog: only a quick second one is held back.
        let mut rt = window(show);
        stand(&mut rt, other, true);
        press(&mut rt, Key::Enter);
        rt.update(|s, _| s.windows.first_mut().departures += 1);
        for _ in 0..2 {
            stand(&mut rt, CLOSE_BUTTON, true);
            press(&mut rt, second.clone());
            assert!(shown(&rt), "a quick press closed the new dialog");
        }
        rt.frame(0.6);
        press(&mut rt, second.clone());
        assert!(!shown(&rt), "the × closes the new dialog later");

        let mut rt = window(show);
        stand(&mut rt, other, true);
        press(&mut rt, Key::Enter);
        press(&mut rt, Key::Tab);
        stand(&mut rt, CLOSE_BUTTON, true);
        press(&mut rt, second.clone());
        assert!(!shown(&rt), "Tab ends the wait");

        let mut rt = window(show);
        stand(&mut rt, CLOSE_BUTTON, false);
        press(&mut rt, second);
        assert!(shown(&rt), "no ring showed where the keyboard was");
    }
}
