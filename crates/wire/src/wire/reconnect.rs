//! What the window shows before Subconscious answers, and how a new try
//! replaces one that was scheduled. The apps run the calls and timers.

use std::time::Duration;

use super::{Link, connect_again_after};
use crate::model::Source;

/// The notice's title, and the status bar's words, before the first answer.
pub const CONNECTING: &str = "Connecting to CortexKit";
/// The same, after a try failed.
pub const NO_LINK: &str = "No link to CortexKit";
/// What anything says that can't be read or sent without a connection.
pub const THERE_IS_NO_LINK: &str = crate::no_link!();
/// The same words inside another sentence.
pub const NO_LINK_REASON: &str = crate::no_link!(reason);
/// The command list's name for a try the person asks for.
pub const TRY_COMMAND: &str = "Try connecting to CortexKit now";

/// Why a live window has no link to Subconscious yet.
#[derive(Clone, Copy)]
pub enum Unlinked<'a> {
    /// The first try is out and has not answered.
    Connecting,
    /// The last try failed, with the reason to show.
    Unavailable(&'a str),
}

/// A window showing the sample fleet, or one that never started a connection,
/// has no retry notice, even if its link state has a reason for being unavailable.
/// Neither has one where Subconscious answered without recognising this copy
/// of Alfonso: it runs, so neither the notice, the offer to start its service
/// nor the welcome fits, and that state has a page of its own.
pub fn unlinked(source: Source, started: bool, link: &Link) -> Option<Unlinked<'_>> {
    if source != Source::Live || !started {
        return None;
    }
    match link {
        Link::Connecting => Some(Unlinked::Connecting),
        Link::Unavailable(reason) => Some(Unlinked::Unavailable(reason)),
        Link::Connected { .. } | Link::Recovery(_) => None,
    }
}

/// What the notice that stands in place of the panes says.
pub struct Notice<'a> {
    /// Its heading: [`CONNECTING`] or [`NO_LINK`].
    pub title: &'static str,
    /// One line under it: what Subconscious is, or why the try failed.
    pub reason: &'a str,
    /// The sentence and button offered after a failed try; none before the
    /// first answer.
    pub retry: Option<Retry>,
    /// A failed try can be investigated whether or not another try is out.
    pub doctor: Option<&'static str>,
}

/// The notice's part about trying again.
pub struct Retry {
    /// The sentence saying the app keeps trying by itself.
    pub after: &'static str,
    /// The button's words: "Try now", or "Trying…" while a try is out.
    pub label: &'static str,
    /// Whether the button takes no press, because a try is out.
    pub disabled: bool,
}

impl Notice<'static> {
    /// The notice while an update restarts CortexKit. It offers nothing to
    /// press: starting the service by hand would get in the update's way.
    pub fn restarting() -> Self {
        use super::update_restart::{RESTARTING, RESTARTING_REASON};
        Self {
            title: RESTARTING,
            reason: RESTARTING_REASON,
            retry: None,
            doctor: None,
        }
    }
}

impl<'a> Unlinked<'a> {
    /// Whether the notice stands in place of the view shown. A view that
    /// works without Subconscious's modules (`works_alone`, such as
    /// Settings) stays.
    pub fn replaces_view(self, works_alone: bool) -> bool {
        !works_alone
    }

    /// Whether the person can ask for a try: only after one has failed.
    pub fn offers_try_now(self) -> bool {
        matches!(self, Self::Unavailable(_))
    }

    /// The notice's words, with `trying` saying whether a try is out now.
    pub fn notice(self, trying: bool) -> Notice<'a> {
        match self {
            Self::Connecting => Notice {
                title: CONNECTING,
                reason: "CortexKit runs your Fonsos on this computer.",
                retry: None,
                doctor: None,
            },
            Self::Unavailable(reason) => Notice {
                title: NO_LINK,
                reason,
                retry: Some(Retry {
                    after: "Alfonso keeps trying every few seconds and connects as soon as \
                            CortexKit answers. After this computer starts, that can take \
                            a minute.",
                    label: if trying { "Trying…" } else { "Try now" },
                    disabled: trying,
                }),
                doctor: Some(crate::doctor::CALL_DOCTOR),
            },
        }
    }
}

/// A try in flight and the history of failures since the last link. The
/// number identifies its answer and any timer left waiting after it failed.
#[derive(Default)]
pub struct Reconnect {
    failures: u32,
    attempt: u64,
    trying: bool,
}

impl Reconnect {
    /// Whether a try is out and has not answered.
    pub fn trying(&self) -> bool {
        self.trying
    }

    /// The number of the newest try, counted from the app's start.
    pub fn attempts(&self) -> u64 {
        self.attempt
    }

    /// A manual try may start while a timer waits, but not beside a call or
    /// after a link. It does not erase the record that sets the next pause.
    pub fn start(&mut self, link: &Link) -> Option<u64> {
        if self.trying || link.is_connected() {
            return None;
        }
        self.attempt += 1;
        self.trying = true;
        Some(self.attempt)
    }

    /// Whether `attempt` is the newest try, so its answer still counts.
    pub fn is_current(&self, attempt: u64) -> bool {
        self.attempt == attempt
    }

    /// Whether the timer set after try `attempt` failed should start the next
    /// try: not when a newer try has started since, or one is out.
    pub fn timer_is_current(&self, attempt: u64) -> bool {
        self.is_current(attempt) && !self.trying
    }

    /// Records a try's answer. After a failure, returns how long to wait
    /// before the next try, longer after each failure in a row; after a
    /// link, returns `None` and forgets the failures.
    pub fn finished(&mut self, failed: bool) -> Option<Duration> {
        self.trying = false;
        if !failed {
            self.failures = 0;
            return None;
        }
        self.failures = self.failures.saturating_add(1);
        Some(connect_again_after(self.failures))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::recognition::Recovery;

    /// The whole sentence and the part of one say the same words.
    #[test]
    fn the_two_forms_of_no_link_agree() {
        assert_eq!(
            THERE_IS_NO_LINK.to_lowercase(),
            format!("{NO_LINK_REASON}.").to_lowercase()
        );
    }

    #[test]
    fn health_link_notice_needs_a_live_started_unlinked_window() {
        let linked = Link::Connected {
            modules: 2,
            ready: 2,
        };
        let unavailable = Link::Unavailable("The socket could not be opened.".into());
        assert!(unlinked(Source::Sample, true, &unavailable).is_none());
        assert!(unlinked(Source::Live, false, &unavailable).is_none());
        assert!(unlinked(Source::Live, true, &linked).is_none());

        let connecting = unlinked(Source::Live, true, &Link::Connecting).unwrap();
        assert!(connecting.replaces_view(false));
        assert!(!connecting.replaces_view(true));
        assert!(!connecting.offers_try_now());
        let notice = connecting.notice(true);
        assert_eq!(notice.title, "Connecting to CortexKit");
        assert_eq!(
            notice.reason,
            "CortexKit runs your Fonsos on this computer."
        );
        assert!(notice.retry.is_none());
        assert_eq!(notice.doctor, None);

        let failed = unlinked(Source::Live, true, &unavailable).unwrap();
        assert!(failed.offers_try_now());
        let notice = failed.notice(false);
        assert_eq!(notice.title, "No link to CortexKit");
        assert_eq!(notice.reason, "The socket could not be opened.");
        assert_eq!(notice.doctor, Some("Call the doctor"));
        let retry = notice.retry.unwrap();
        assert!(
            retry
                .after
                .starts_with("Alfonso keeps trying every few seconds")
        );
        assert_eq!((retry.label, retry.disabled), ("Try now", false));
        let notice = failed.notice(true);
        assert_eq!(notice.doctor, Some("Call the doctor"));
        let retry = notice.retry.unwrap();
        assert_eq!((retry.label, retry.disabled), ("Trying…", true));
    }

    #[test]
    fn health_link_a_manual_try_replaces_the_timer_without_resetting_the_pause() {
        let mut retry = Reconnect::default();
        let first = retry.start(&Link::Connecting).unwrap();
        assert!(retry.trying());
        assert!(retry.start(&Link::Connecting).is_none());
        assert!(!retry.timer_is_current(first));
        assert_eq!(retry.finished(true), Some(Duration::from_secs(1)));
        assert!(retry.timer_is_current(first));
        let failed = Link::Unavailable("Not running".into());
        let manual = retry.start(&failed).unwrap();
        assert!(!retry.is_current(first));
        assert_eq!(retry.finished(true), Some(Duration::from_secs(2)));
        assert!(!retry.timer_is_current(first));
        assert!(retry.timer_is_current(manual));
        // An answer that didn't recognise this copy is a failed try like any
        // other: the next one may start, after the usual pause.
        let unrecognised = Link::Recovery(Recovery::Installed);
        for (link, seconds) in [(&failed, 3), (&unrecognised, 5), (&failed, 5)] {
            assert!(retry.start(link).is_some());
            assert_eq!(retry.finished(true), Some(Duration::from_secs(seconds)));
        }
        assert!(retry.start(&failed).is_some());
        assert_eq!(retry.finished(false), None);
        assert!(
            retry
                .start(&Link::Connected {
                    modules: 1,
                    ready: 1
                })
                .is_none()
        );
    }
}
