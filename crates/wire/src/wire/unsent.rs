//! What a room's post, a chat's message and a question about an ask do
//! while their module hasn't taken them, the same for each: which failures
//! prove that nothing was taken and can pass by waiting, how long one the
//! module couldn't take for now waits before the app sends it again by
//! itself under its first request, when a post's or a message's mark begins
//! to show, and the words of the marks. The words follow the phone's outbox,
//! so a message reads the same on both.

use std::time::Duration;

use subc_client_rs::CallError;

/// Why a write wasn't taken for now: the module couldn't be reached,
/// wasn't running or was busy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wait {
    /// Why, in words for the person.
    pub reason: String,
    /// The module or this computer couldn't be reached, rather than being
    /// busy or starting.
    pub unreachable: bool,
    /// How long the module asked to be left alone, when it said.
    pub retry_after: Option<Duration>,
}

/// What a write to Prefrontal that failed with `error`, told to the person
/// as `reason`, waits for: nothing of it was taken, and the same request can
/// go through later. None when it may have arrived, or when waiting won't
/// change the answer.
pub fn wait_for(error: &CallError, reason: &str) -> Option<Wait> {
    if matches!(error, CallError::Module(_)) {
        return refused_for_now(reason, super::asked_to_wait(error));
    }
    (!super::maybe_sent(error) && super::waiting_helps(error)).then(|| Wait {
        reason: reason.into(),
        // The daemon refusing a route to a module that is starting or
        // restarting is a module to wait for; any other failure to get
        // there is one that can't be reached. A computer that needs an
        // update, or an app that does, has its own words in `reason`.
        unreachable: error.route_open_refusal().is_none()
            && super::conn::TooOld::from_call(error).is_none(),
        retry_after: None,
    })
}

/// [`wait_for`] for a refusal the module itself gave, which can pass only
/// when `reason` says that it was starting or busy. `retry_after` is how
/// long it asked to be left alone, when it said.
pub fn refused_for_now(reason: &str, retry_after: Option<Duration>) -> Option<Wait> {
    super::busy_write(reason).then(|| Wait {
        reason: reason.into(),
        unreachable: false,
        retry_after,
    })
}

/// How long a waiting post or message still reads as on its way, before its
/// mark says it waits: a module that restarts is often back sooner.
pub const MARK_AFTER: Duration = Duration::from_secs(6);

/// How long a waiting post or message waits before the app sends it again
/// by itself: 5 s, or what the module asked for when it said, at least 30 s.
pub fn resend_wait(retry_after: Option<Duration>) -> Duration {
    retry_after.map_or(Duration::from_secs(5), |after| {
        after.max(Duration::from_secs(30))
    })
}

/// What a post or message on its way says; one that waits for its module
/// says it too, until it has waited [`MARK_AFTER`].
pub const SENDING: &str = "Sending\u{2026}";
/// What pressing a waiting post's or message's mark does: send it now.
pub const TRY_NOW: &str = "Try now";
/// The mark of a post or message that was refused.
pub const COULDNT_BE_SENT: &str = "Couldn\u{2019}t be sent";
/// The mark of a post or message whose answer was lost.
pub const MAY_NOT_HAVE_ARRIVED: &str = "May not have arrived";
/// Why sending again a post or message that may have arrived is the
/// person's call.
pub const POSTS_TWICE: &str = "If it already arrived, sending it again posts it twice.";
/// Why a post or message kept from before the app last closed may have
/// arrived: it was on its way, with no answer yet.
pub const CLOSED_WHILE_SENDING: &str = "The app closed while it was on its way.";

/// The mark of a post or message that waits for `module`: "Can't reach
/// ‹module›" when it or this computer couldn't be reached, and "Waiting for
/// ‹module›" when it was starting, restarting or busy.
pub fn waiting_line(module: &str, unreachable: bool) -> String {
    let module = crate::module_names::label(module);
    if unreachable {
        format!("Can\u{2019}t reach {module}")
    } else {
        format!("Waiting for {module}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module that names no wait is tried again every five seconds; one
    /// that names a wait is left that long, and never less than thirty.
    #[test]
    fn a_wait_is_five_seconds_or_what_the_module_asks_and_at_least_thirty() {
        assert_eq!(resend_wait(None), Duration::from_secs(5));
        assert_eq!(
            resend_wait(Some(Duration::from_secs(2))),
            Duration::from_secs(30)
        );
        assert_eq!(
            resend_wait(Some(Duration::from_secs(41))),
            Duration::from_secs(41)
        );
    }

    #[test]
    fn a_waiting_mark_names_its_module() {
        assert_eq!(
            waiting_line("occipital", true),
            "Can\u{2019}t reach Chat Views"
        );
        assert_eq!(
            waiting_line("prefrontal", false),
            "Waiting for Agent Coordination"
        );
    }
}
