//! Tests of `crate::wire::analytics` that need a page: its words, rows or controls.

use crate::wire::analytics::*;
use subc_client_rs::CallError;

#[test]
fn scoped_reads_keep_the_spending_trackers_connection_messages() {
    for (error, expected) in [
        (
            CallError::NotSent("internal connection detail".into()),
            "Spending Tracker can’t be reached right now.",
        ),
        (
            CallError::OutcomeUnknown("internal timeout detail".into()),
            "Spending Tracker didn’t answer in time.",
        ),
    ] {
        assert_eq!(crate::analytics::describe(&error), expected);
        assert_eq!(
            Failure::from_call(&error),
            Failure::Transport(expected.into())
        );
    }
}
