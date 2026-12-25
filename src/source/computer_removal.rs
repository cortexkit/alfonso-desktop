//! Where the requests for removing a computer from the account will go out.
//!
//! Nothing is sent yet. Connected Devices doesn't have the three operations
//! (`callosum.account_removal_start`, `_watch` and `_cancel`), and the vault
//! has no way to say that a key was changed, so [`send`] stands for all of
//! them and does nothing. While that is so the pages are off
//! (`alfonso_core::panes::computers::removal::OFFERED`).

use alfonso_core::panes::computers::desktop::Way;

use crate::state::App;

/// What a press in the removal's dialog asks for.
#[expect(dead_code, reason = "nothing reads them until they can be sent")]
pub(crate) enum Request {
    /// Start the removal of this device, or make a new page for it. The
    /// answer has the form of the watch's notices; its page is to be opened
    /// once, by this app alone, and its address never logged. A new page
    /// ends the removal before it (`replaced`): what still arrives about
    /// that one's id is to be dropped, because the app follows the new one.
    Start { fingerprint: String, way: Way },
    /// End the removal with this id before the sign-in.
    Cancel { removal: String },
    /// The person changed this key, on all of their computers' lists.
    KeyDone { fingerprint: String, key: String },
}

/// Does nothing: there is no operation to send any of these with yet. The
/// caller has passed the input gate for `Start` and `Cancel`. `KeyDone` gets
/// its own gate operation once the vault has named the request for it.
pub(crate) fn send(_: &mut App, _: Request) {}
