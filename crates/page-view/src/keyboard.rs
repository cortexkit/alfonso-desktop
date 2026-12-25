use std::cell::{Cell, RefCell};

#[derive(Clone, Copy)]
pub(super) enum Key {
    Other,
    EscapeDown {
        modified: bool,
        fullscreen: bool,
        repeat: bool,
    },
    EscapeUp,
    /// The view was hidden or no longer owns the keyboard.
    Cancel,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Press {
    #[default]
    Idle,
    Pass,
    Take,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Action {
    Pass,
    Consume,
    Return,
}

fn decide(press: Press, key: Key) -> (Press, Action) {
    match key {
        Key::Other => (press, Action::Pass),
        Key::Cancel => (Press::Idle, Action::Pass),
        Key::EscapeUp if press == Press::Take => (Press::Idle, Action::Return),
        Key::EscapeUp => (Press::Idle, Action::Pass),
        Key::EscapeDown { .. } if press == Press::Take => (press, Action::Consume),
        Key::EscapeDown { .. } if press == Press::Pass => (press, Action::Pass),
        Key::EscapeDown { repeat: true, .. } => (press, Action::Pass),
        Key::EscapeDown {
            modified,
            fullscreen,
            ..
        } => {
            if modified || fullscreen {
                (Press::Pass, Action::Pass)
            } else {
                // Keep all repeats in the view. Returning focus on key-down
                // could send the same physical press to the app again.
                (Press::Take, Action::Consume)
            }
        }
    }
}

#[derive(Default)]
pub(super) struct EscapePress(Cell<Press>);

impl EscapePress {
    pub(super) fn key(&self, key: Key) -> Action {
        let (next, action) = decide(self.0.get(), key);
        self.0.set(next);
        action
    }
}

#[derive(Default)]
pub(super) struct Keyboard {
    press: EscapePress,
    returned: Cell<bool>,
    wake: RefCell<Option<Box<dyn Fn()>>>,
}

impl Keyboard {
    pub(super) fn consume(&self, key: Key) -> bool {
        match self.press.key(key) {
            Action::Pass => false,
            Action::Consume => true,
            Action::Return => {
                // The host transfers focus outside the input callback. The
                // engine must finish consuming the release first.
                self.returned.set(true);
                if let Some(wake) = self.wake.borrow().as_ref() {
                    wake();
                }
                true
            }
        }
    }

    pub(super) fn cancel(&self) {
        self.press.key(Key::Cancel);
        self.returned.set(false);
    }

    pub(super) fn set_waker(&self, wake: impl Fn() + 'static) {
        *self.wake.borrow_mut() = Some(Box::new(wake));
    }

    pub(super) fn take_return(&self) -> bool {
        self.returned.replace(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: Key = Key::EscapeDown {
        modified: false,
        fullscreen: false,
        repeat: false,
    };
    const REPEAT: Key = Key::EscapeDown {
        modified: false,
        fullscreen: false,
        repeat: true,
    };

    #[test]
    fn only_unmodified_escape_returns_keyboard() {
        let press = EscapePress::default();
        assert_eq!(press.key(Key::Other), Action::Pass);
        assert_eq!(
            press.key(Key::EscapeDown {
                modified: true,
                fullscreen: false,
                repeat: false
            }),
            Action::Pass
        );
        assert_eq!(press.key(Key::EscapeUp), Action::Pass);
        assert_eq!(press.key(DOWN), Action::Consume);
        assert_eq!(press.key(Key::EscapeUp), Action::Return);
    }

    #[test]
    fn escape_in_fullscreen_stays_with_the_player() {
        let press = EscapePress::default();
        assert_eq!(
            press.key(Key::EscapeDown {
                modified: false,
                fullscreen: true,
                repeat: false
            }),
            Action::Pass,
            "Escape in fullscreen must stay with the player"
        );
        assert_eq!(
            press.key(REPEAT),
            Action::Pass,
            "leaving fullscreen does not change who owns the press"
        );
        assert_eq!(press.key(Key::EscapeUp), Action::Pass);
    }

    #[test]
    fn held_escape_returns_keyboard_once_on_release() {
        let press = EscapePress::default();
        assert_eq!(press.key(DOWN), Action::Consume);
        assert_eq!(press.key(REPEAT), Action::Consume);
        assert_eq!(press.key(REPEAT), Action::Consume);
        assert_eq!(press.key(Key::EscapeUp), Action::Return);
        assert_eq!(press.key(Key::EscapeUp), Action::Pass);
    }

    fn cancelled_press_starts_again() {
        let press = EscapePress::default();
        assert_eq!(press.key(DOWN), Action::Consume);
        assert_eq!(press.key(Key::Cancel), Action::Pass);
        assert_eq!(press.key(REPEAT), Action::Pass);
        assert_eq!(press.key(Key::EscapeUp), Action::Pass);
        assert_eq!(press.key(DOWN), Action::Consume);
        assert_eq!(press.key(Key::EscapeUp), Action::Return);
    }

    #[test]
    fn hiding_cancels_a_press() {
        cancelled_press_starts_again();
    }

    #[test]
    fn deactivating_cancels_a_press() {
        cancelled_press_starts_again();
    }

    #[test]
    fn an_unpaired_release_is_not_consumed() {
        assert_eq!(EscapePress::default().key(Key::EscapeUp), Action::Pass);
    }
}
