//! Which supplied link a computer may use. Only the greatest sequence number
//! seen for each computer is remembered, so a link the app has replaced or
//! lost can never come back, while a link supplied again unchanged costs
//! nothing.

use std::sync::Arc;

use super::{Active, Binding};
use crate::wire::conn::Conn;

/// What to do with one computer's entries in a reconcile.
pub(super) enum Verdict<'a> {
    /// Use this link under its sequence number, replacing any earlier one.
    Connect(&'a Binding),
    /// The link in use was supplied again unchanged.
    Keep,
    /// Refuse the entries and stop using any link the computer had.
    Refuse,
}

/// Decide one computer's entries. `seen` is the greatest sequence number
/// ever supplied for it, `None` for a computer never supplied before.
pub(super) fn judge<'a>(
    seen: Option<u64>,
    active: Option<&Active>,
    entries: &[&'a Binding],
) -> Verdict<'a> {
    // Two links for one computer in one call: neither can be trusted.
    let [entry] = entries else {
        return Verdict::Refuse;
    };
    if seen.is_none_or(|seen| entry.generation > seen) {
        return Verdict::Connect(entry);
    }
    match active {
        Some(active)
            if active.sequence == entry.generation && identical(&active.conn, &entry.conn) =>
        {
            Verdict::Keep
        }
        // The number in use with a different link, a number lower than one
        // already seen, or the number of a link that was lost or refused.
        _ => Verdict::Refuse,
    }
}

/// Whether two links are the very same one. The pairing fingerprint alone
/// is not enough: a new link to the same computer has the same fingerprint
/// and must come with a new sequence number.
fn identical(left: &Conn, right: &Conn) -> bool {
    match (left, right) {
        (Conn::Here(left), Conn::Here(right)) => Arc::ptr_eq(left, right),
        (
            Conn::Paired {
                fingerprint: left_fingerprint,
                link: left,
                ..
            },
            Conn::Paired {
                fingerprint: right_fingerprint,
                link: right,
                ..
            },
        ) => left_fingerprint == right_fingerprint && Arc::ptr_eq(left, right),
        _ => false,
    }
}
