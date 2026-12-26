//! Where saving a budget's changes stands, as the daemon's plan for them
//! says.

use crate::panes::computer_check;

/// What the review says once the person cancelled verifying it's them: the
/// changes stay.
pub const DECLINED: &str = concat!(
    "Nothing changed. ",
    computer_check::verify_its_you!(did_not_complete),
    "."
);

/// Where saving is: what the plan for the held changes says, or that it
/// went to be approved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saving {
    /// The person is still changing an open row: no plan is asked for yet.
    Unsettled,
    /// The plan is on its way.
    Checking,
    /// No plan can be made now, for this reason.
    Blocked(String),
    /// The plan was refused, in its words.
    Refused(String),
    /// A plan that can be saved: whether every change only tightens a
    /// limit, and whether this computer's settings aren't protected yet,
    /// so saving applies at once.
    Ready {
        tightening_only: bool,
        unstamped: bool,
    },
    /// Saving was pressed, and this computer's check is showing.
    Waiting { asks: bool },
    /// The person didn't confirm the check; the changes stay.
    Declined,
    /// Saving failed, in the daemon's words; the changes stay.
    Failed(String),
}
