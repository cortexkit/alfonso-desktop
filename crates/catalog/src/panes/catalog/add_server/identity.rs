//! The server one add put in Service Connections, followed through the
//! overview after a browser add, which alone lets its sign-in start.
//!
//! The add's answer names the server's `connection_id`. Its row is the one
//! row holding that id, added at the exact address
//! ([`add_mcp::seen`]); the address and `origin: added` alone prove only
//! that some added server is there. Only an overview read sent after the
//! add counts, and an answer to a read older than one already judged is
//! passed over, so answers arriving out of order can't turn the page back.
//!
//! The first counted overview listing the row establishes the server.
//! Absence before then means not listed yet. Once established, any counted
//! overview without the row, or with another server at the address, means
//! it was removed or replaced, and the opening is over for good, even if a
//! row with the same values comes back.
//!
//! A change of the daemon link ends it for good too, listed or not yet: the
//! overview couldn't be watched through the gap, and a removed server's id
//! may be given to a later add, so no listing read afterwards can show it
//! is still the same server. Nothing read before or after the change lets
//! Sign in… start from this opening again.

use crate::panes::connections::tools::shared::Stamp;
use crate::wire::connections::add_mcp::{self, Seen};
use crate::wire::connections::{Health, Overview};

/// What the sign-in page shows of the added server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// No overview read since the add has listed it yet: Sign in… waits.
    Waiting,
    /// The last read failed: Sign in… waits, and Check again reads once
    /// more. `checking` while that read is out.
    Unchecked { checking: bool },
    /// Listed, waiting for its sign-in: Sign in… may start it.
    SignIn,
    /// Listed in another state, such as active through a sign-in kept for
    /// the address before: shown as it is, with no Sign in offer.
    Status(Health),
    /// The overview can't tell which row is the server now.
    Unclear,
    /// Removed or replaced since: nothing starts from this opening.
    Gone,
    /// The daemon link changed since the add, so nothing can show this is
    /// still the same server: nothing starts from this opening, and the
    /// page says so without saying it was removed ([`super::UNCONFIRMED`]).
    Unconfirmed,
}

impl Shows {
    /// Whether nothing the overview says can change the page any more.
    fn over(self) -> bool {
        matches!(self, Shows::Gone | Shows::Unconfirmed)
    }
}

/// The overview read Check again asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    /// None is out.
    Idle,
    /// Asked for, and not yet sent.
    Asked,
    /// Sent, as this stamp: it stays current until it, or a read sent
    /// after it, has been judged.
    Sent(Stamp),
}

/// One added server, as the overview has shown it since the add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    connection_id: String,
    url: String,
    /// The first read sent after the add: only answers to it, or to a read
    /// sent later, count.
    after: Option<Stamp>,
    /// The latest read whose answer was judged: an answer to that read or
    /// an older one is passed over.
    judged: Option<Stamp>,
    check: Check,
    established: bool,
    shows: Shows,
}

impl Identity {
    /// The server added as `connection_id` at exactly `url`.
    pub fn new(connection_id: String, url: String) -> Self {
        Self {
            connection_id,
            url,
            after: None,
            judged: None,
            check: Check::Idle,
            established: false,
            shows: Shows::Waiting,
        }
    }

    pub fn connection_id(&self) -> &str {
        &self.connection_id
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn shows(&self) -> Shows {
        match self.shows {
            Shows::Unchecked { .. } => Shows::Unchecked {
                checking: self.check != Check::Idle,
            },
            shows => shows,
        }
    }

    /// Whether the overview has listed the server since the add.
    pub fn established(&self) -> bool {
        self.established
    }

    /// Whether Sign in… may start the sign-in now. A press asks at the
    /// press and again before the sign-in starts, so a press held across a
    /// change starts nothing. It checks its other facts (the Connect row's
    /// offer, the account) itself.
    pub fn may_sign_in(&self) -> bool {
        self.shows == Shows::SignIn
    }

    /// An overview read was sent after the add, as `sent`.
    pub fn overview_sent(&mut self, sent: Stamp) {
        self.after.get_or_insert(sent);
    }

    /// Check again after a failed read: true when one more read may go now,
    /// which needs no read that Check again asked for to be current still.
    /// The caller sends it and hands its stamp to [`Identity::checked_sent`],
    /// or says it couldn't go ([`Identity::checked_unsent`]).
    pub fn check_again(&mut self) -> bool {
        if !matches!(self.shows, Shows::Unchecked { .. }) || self.check != Check::Idle {
            return false;
        }
        self.check = Check::Asked;
        true
    }

    /// The read Check again asked for was sent, as `sent`.
    pub fn checked_sent(&mut self, sent: Stamp) {
        self.overview_sent(sent);
        if self.check == Check::Asked {
            self.check = Check::Sent(sent);
        }
    }

    /// The read Check again asked for couldn't be sent.
    pub fn checked_unsent(&mut self) {
        if self.check == Check::Asked {
            self.check = Check::Idle;
        }
    }

    /// The overview read stamped `sent` answered, or failed (`None`). True
    /// when what the page shows changed.
    pub fn overview_answered(&mut self, sent: Stamp, overview: Option<&Overview>) -> bool {
        let before = self.shows();
        let counted = self.after.is_some_and(|after| sent >= after)
            && self.judged.is_none_or(|judged| sent > judged)
            && !self.shows.over();
        if !counted {
            return false;
        }
        self.judged = Some(sent);
        // A read Check again sent is current until it, or a later one, is
        // judged. One asked for and not yet sent stays asked.
        if matches!(self.check, Check::Sent(check) if check <= sent) {
            self.check = Check::Idle;
        }
        self.shows = match overview
            .map(|overview| add_mcp::seen(overview, &self.connection_id, &self.url))
        {
            None => Shows::Unchecked { checking: false },
            Some(Seen::Replaced) => Shows::Gone,
            Some(Seen::Missing) if self.established => Shows::Gone,
            Some(Seen::Missing) => Shows::Waiting,
            Some(Seen::Ambiguous) => Shows::Unclear,
            Some(Seen::Row(row)) => {
                self.established = true;
                match row.state {
                    Health::AuthRequired => Shows::SignIn,
                    state => Shows::Status(state),
                }
            }
        };
        self.shows() != before
    }

    /// The server was seen removed or replaced some other way, such as a
    /// sign-in's own check: the opening is over for good.
    pub fn lost(&mut self) {
        self.shows = Shows::Gone;
        self.check = Check::Idle;
    }

    /// The daemon link changed: the opening can never offer Sign in…
    /// again, whatever is read afterwards, and no Check again stays out.
    /// An opening already over stays as it was.
    pub fn link_changed(&mut self) {
        if !self.shows.over() {
            self.shows = Shows::Unconfirmed;
        }
        self.check = Check::Idle;
    }
}

#[cfg(test)]
mod tests;
