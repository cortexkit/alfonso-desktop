//! Trust this build, the page's button for a macOS development build that
//! Subconscious doesn't trust yet, where it can be asked to. A press sends one
//! request, which names the bundle this copy runs from and the code hash on the
//! page. Subconscious then has the system ask the person, in a window of its
//! own.
//!
//! What the person allows is that this very program may read their chats and
//! answer approvals. So a press counts only for what the window showed when it
//! was made, the way [`super::reopen`] tracks it, and only while the program's
//! file is still the one this copy started from. No window that a script
//! drives, or that is drawn only for a picture, shows the button over a real
//! connection.
//!
//! One attempt runs at a time, whichever window it was pressed in, and all of
//! them show how it goes ([`Approval`](alfonso_core::wire::recognition::trust::Approval)).

use alfonso_core::gate::Operation;
use alfonso_core::wire::recognition::{Button, Cdhash, Page, Recovery};
use rune::{El, LiveRegion, Tx};

use super::{PRIMARY, TrustCommand, reopen};
use crate::shown::Shown;
use crate::state::App;

/// The page for `state`, with the command as the last look at the program
/// allowed it.
pub(super) fn page(s: &App, state: &Recovery) -> Page {
    let mut state = state.clone();
    if let Recovery::Untrusted { can_ask, .. } = &mut state {
        *can_ask &= may_act(s);
    }
    state.page(
        s.trust_command.shown.clone(),
        &s.data.trust,
        s.data.recognised,
    )
}

/// Whether what is pressed here can be the person's. With no connection the
/// app shows a scene, whose button does nothing.
fn may_act(s: &App) -> bool {
    s.live.is_none() || !s.windows.iter().any(|window| window.gate.looks_only())
}

/// The button, with its press bound to the build the page shows and to the
/// check numbered `check`.
pub(super) fn button(control: El, check: Option<u64>, shown: Cdhash) -> El {
    reopen::pressing(control, check, move |s, tx| press(s, check, &shown, tx))
}

fn press(s: &mut App, check: Option<u64>, shown: &Cdhash, tx: &mut Tx) {
    #[cfg(test)]
    super::tests::pressed(Button::Trust);
    let Some(target) = reopen::Target::now(s, check, tx) else {
        return;
    };
    // Asked for every press, since it also counts the clicks of a double one.
    let kind = s.press_kind(PRIMARY, tx);
    let meant = reopen::still_meant(s, target, tx);
    if rune::quitting() {
        return;
    }
    let offered = super::shows(s).is_some_and(|state| {
        matches!(state, Recovery::Untrusted { cdhash, .. } if cdhash == shown)
            && page(s, state).button() == Some(Button::Trust)
    });
    // A newer check can have started or ended before the window heard of it,
    // and then this gives no hold.
    let hold = check
        .filter(|_| meant && offered)
        .and_then(|check| s.live.as_ref()?.hold_tries(check));
    let Some(hold) = hold else {
        alfonso_core::log_line!(
            "recovery: the press on {PRIMARY} did nothing: something changed since it began"
        );
        return;
    };
    let Some(request) = Shown::peek(&s.trust_command).request(shown) else {
        // The page takes the button away with the command.
        super::look_again(s);
        alfonso_core::log_line!(
            "recovery: the press on {PRIMARY} did nothing: this program was replaced"
        );
        return;
    };
    // Refused, the press lets go of the hold and the checks go on.
    if !s.allows_press(
        target.window,
        PRIMARY,
        &Operation::trust_build(&request),
        kind,
    ) {
        return;
    }
    if s.data.trust.begin()
        && let Some(live) = &*s.live
    {
        live.ask_to_trust(hold, request);
    }
}

impl TrustCommand {
    /// The request to trust the running build as the one with `cdhash`, after
    /// a new look at its file.
    fn request(
        &self,
        cdhash: &Cdhash,
    ) -> Option<alfonso_core::wire::recognition::trust::TrustRequest> {
        self.program.as_ref()?.trust_request_by(cdhash, self.look)
    }
}

/// Has a screen reader say `words` once, in the first window that draws them,
/// each time the page has something new to say of the attempt. The keyboard
/// stays where it is, so nothing else would tell of it.
pub(super) fn spoken_mark(s: &App, words: Option<String>) -> El {
    let changes = s.data.trust.changes();
    super::mark(format!("recovery-said-{changes}")).on_mount(move |s: &mut App, tx: &mut Tx| {
        tx.live_only();
        // Nothing drawn reads it.
        let command = Shown::quiet(&mut s.trust_command);
        if std::mem::replace(&mut command.said, changes) == changes {
            return;
        }
        if let Some(words) = &words {
            #[cfg(test)]
            super::tests::spoke(words);
            tx.announce(words.clone(), LiveRegion::Polite);
        }
    })
}
