//! A dialog that acts for the person on one thing is open in one window at
//! most: an ask, a device approval, a command on one chat, and Stop
//! everything for one Alfonso. Its fields, its picks, its hold and the reply
//! it waits for then live in one place, and two windows can never send the
//! same answer twice or hold the same stop at once. Two different asks may
//! still be open in two windows.
//!
//! When the person opens such a dialog in one window while another window
//! holds it, the window holding it is brought forward instead. Where the
//! system won't bring it forward, the dialog moves, with everything typed
//! and picked in it, into the window the person is in.

/// How an opening came about, which decides what happens when another
/// window already holds the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The person's press or key, while its input handler runs: only then
    /// will the window system let the app bring another of its windows
    /// forward and give it the keyboard.
    Press,
    /// The person's action, finished after its input handler returned (a
    /// command picked in the command list runs once the list has closed).
    /// The system may refuse to bring a window forward then, so the dialog
    /// comes to the window the person is in.
    Later,
    /// Nothing the person did: a reply, a timer or another window's change.
    /// Bringing a window forward then would take the keyboard from whatever
    /// the person is doing, so the window holding the dialog keeps it as it
    /// is.
    Itself,
}

/// What opening the dialog in one window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// No other window holds it: it opens in this one.
    Open,
    /// Bring the window holding it forward, and open nothing here.
    Raise,
    /// Take it from the window holding it and open it in this one.
    Move,
    /// Leave it with the window holding it, and open nothing here.
    Leave,
}

/// What opening the dialog in one window does, given whether another
/// window holds it and how the opening came about.
pub fn plan(held_elsewhere: bool, by: By) -> Plan {
    if !held_elsewhere {
        return Plan::Open;
    }
    match by {
        By::Press => Plan::Raise,
        By::Later => Plan::Move,
        By::Itself => Plan::Leave,
    }
}

/// What the window system answered when asked to bring a window forward
/// and give it the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activation {
    /// It is in front with the keyboard, or already was.
    Activated,
    /// The request went out; the system finishes it in its own time (X11,
    /// where the window manager decides).
    Requested,
    /// The system has no such request (Wayland).
    Unsupported,
    /// The window is hidden or closed.
    Unavailable,
    /// The system refused the request, or it could not be sent.
    Denied,
}

/// Whether bringing the holding window forward did the work. Otherwise the
/// dialog moves into the window the person is in, so they reach it there.
pub fn raised(activation: Activation) -> bool {
    matches!(activation, Activation::Activated | Activation::Requested)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_no_other_window_holds_opens_here_however_it_was_asked_for() {
        for by in [By::Press, By::Later, By::Itself] {
            assert_eq!(plan(false, by), Plan::Open);
        }
    }

    #[test]
    fn a_held_dialog_is_raised_on_a_press_moved_after_one_and_left_otherwise() {
        assert_eq!(plan(true, By::Press), Plan::Raise);
        assert_eq!(plan(true, By::Later), Plan::Move);
        assert_eq!(plan(true, By::Itself), Plan::Leave);
    }

    #[test]
    fn only_a_window_brought_forward_or_on_its_way_keeps_the_dialog() {
        assert!(raised(Activation::Activated));
        assert!(raised(Activation::Requested));
        for refused in [
            Activation::Unsupported,
            Activation::Unavailable,
            Activation::Denied,
        ] {
            assert!(!raised(refused), "{refused:?} moves the dialog");
        }
    }
}
