//! The id of a chat row that shows a tool call the model gave an id. A
//! row's id is its keyboard target (`row-{id}`) and the key its stripes are
//! drawn under.
//!
//! The row keeps one id from the moment the display stream announces the
//! call until the call's stored part alone stands for it, so a call the
//! person picked stays picked when its reply is saved. Where the call
//! stands can't give that id: the stream places a call by its order, and a
//! runner that can't order a saved reply's parts saves them by index, which
//! needn't match the order. Both copies carry the id the model gave the
//! call, and both belong to the reply the stream first named
//! ([`Transcript::streamed_as`]; Pi saves a reply under another id than the
//! one it streamed it under). The row's id is made of those two.
//!
//! Other rows are named by place: `{reply}:o{order}` by the stream's order
//! and `{message}:{index}` by a stored part's index. Both end in digits
//! after `:` or `:o`. A call's row id ends in `:c` and the length of the
//! call's id in bytes, so it is never read as either, and the length says
//! where the call's id begins whatever colons the reply's name or the
//! call's id hold.
//!
//! [`Transcript::streamed_as`]: crate::transcript::Transcript::streamed_as

use std::collections::HashSet;

use crate::transcript::{Block, BlockKind, Message, Part};

/// The row id of the call `call_id` in the reply first streamed as `reply`.
pub fn id(reply: &str, call_id: &str) -> String {
    format!("{reply}:{call_id}:c{}", call_id.len())
}

/// The reply's name and the call's id in a row id [`id`] made; `None` for
/// any other row id.
pub fn parse(row: &str) -> Option<(&str, &str)> {
    // The length holds no colon, so the last `:c` is the one before it.
    let (named, length) = row.rsplit_once(":c")?;
    if !length.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let start = named.len().checked_sub(length.parse().ok()?)?;
    let reply = named.get(..start)?.strip_suffix(':')?;
    let call_id = named.get(start..)?;
    // Only the one spelling `id` gives (no leading zero in the length), so
    // no two row ids name the same call.
    (!call_id.is_empty() && id(reply, call_id) == row).then_some((reply, call_id))
}

/// The id the model gave the call a stored part holds, when it gave one.
pub fn of_part(part: &Part) -> Option<&str> {
    match part {
        Part::Tool {
            call_id: Some(call_id),
            ..
        } if !call_id.is_empty() => Some(call_id),
        _ => None,
    }
}

/// The id the model gave the call a live tool block shows, when it gave
/// one.
pub fn of_block(block: &Block) -> Option<&str> {
    if block.kind != BlockKind::Tool {
        return None;
    }
    block
        .call_id
        .as_deref()
        .or(block.call.as_ref().map(|call| call.call_id.as_str()))
        .filter(|call_id| !call_id.is_empty())
}

/// The one part of `message` that is the call `call_id`, and its index
/// among the parts. A message holding two calls with that id can't say
/// which one a row is, so it gives neither.
pub fn stored_part<'m>(message: &'m Message, call_id: &str) -> Option<(usize, &'m Part)> {
    let mut named = message
        .parts
        .iter()
        .enumerate()
        .filter(|(_, part)| of_part(part) == Some(call_id));
    let one = named.next()?;
    named.next().is_none().then_some(one)
}

/// A repeated id can't name a row. Check each source in one pass instead
/// of scanning every other call for each row on every display update.
/// A check with at most one call needs no allocation.
pub(super) fn repeated<'a>(mut ids: impl Iterator<Item = &'a str>) -> HashSet<&'a str> {
    let mut repeated = HashSet::new();
    if let (Some(first), Some(second)) = (ids.next(), ids.next()) {
        let mut seen = HashSet::from([first]);
        for id in std::iter::once(second).chain(ids) {
            if !seen.insert(id) {
                repeated.insert(id);
            }
        }
    }
    repeated
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row id made of names holding colons, digits and the markers of the
    /// other ids reads back as the same two names.
    #[test]
    fn a_call_row_reads_back_whatever_its_names_hold() {
        for (reply, call_id) in [
            ("msg_1", "toolu_1"),
            ("pi:step", "first"),
            ("m", "x:o5"),
            ("m", "x:c5"),
            ("m:c4:x", "5"),
            ("a:", ":b:"),
            ("", "c"),
            ("live-8dd7", "call:ordered:c12"),
            ("é:ü", "ß:7"),
        ] {
            let row = id(reply, call_id);
            assert_eq!(parse(&row), Some((reply, call_id)), "{row}");
        }
    }

    /// Ids by order or by index are never read as a call's, whatever their
    /// names hold, and a call's row id never ends the way theirs do.
    #[test]
    fn rows_by_place_are_never_calls_and_calls_never_rows_by_place() {
        for row in [
            "m:o0",
            "m:2",
            "pi:step:o2",
            "m:c3:1",
            "m:x:c1:o1",
            "m:c",
            "m:c-1",
            "m:c+1",
            "m:x:c01",
            "m:x:c2",
            "x:c1",
            ":c0",
        ] {
            assert_eq!(parse(row), None, "{row}");
        }
        for (reply, call_id) in [("m", "o5"), ("m", "5"), ("m:o", "1"), ("m", "x:3")] {
            let row = id(reply, call_id);
            let (_, end) = row.rsplit_once(':').unwrap();
            assert!(end.parse::<usize>().is_err(), "{row} reads as an index");
            assert!(
                end.strip_prefix('o')
                    .is_none_or(|order| order.parse::<u64>().is_err()),
                "{row} reads as an order"
            );
        }
    }

    /// Two parts of one message with the same call's id name neither, and
    /// an empty id names nothing.
    #[test]
    fn a_call_id_held_twice_names_no_part() {
        let message: Message = serde_json::from_value(serde_json::json!({
            "messageId": "m", "role": "assistant", "parts": [
                {"type": "tool", "tool": "read", "callId": "twice"},
                {"type": "tool", "tool": "read", "callId": "once"},
                {"type": "tool", "tool": "read", "callId": "twice"},
                {"type": "tool", "tool": "read", "callId": ""}
            ]
        }))
        .unwrap();
        assert_eq!(stored_part(&message, "once").map(|(at, _)| at), Some(1));
        assert!(stored_part(&message, "twice").is_none());
        assert!(stored_part(&message, "").is_none());
        assert_eq!(of_part(&message.parts[3]), None);
        assert_eq!(
            repeated(message.parts.iter().filter_map(of_part)),
            HashSet::from(["twice"])
        );
    }
}
