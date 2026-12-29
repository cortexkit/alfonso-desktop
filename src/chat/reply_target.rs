//! What a press on a reply to an ask opens, from what this computer has read
//! of the asks.

use super::items::AskReplyCard;

/// The ask this reply can open, and how it stands as far as was read.
pub(super) fn reply_target<'a>(
    reply: &'a AskReplyCard,
    has_alfonso: bool,
    calls: &'a alfonso_core::wire::ask_calls::AskCalls,
) -> Option<(&'a str, alfonso_core::wire::ask_calls::Standing)> {
    use alfonso_core::wire::ask_calls::{Ended, Standing};
    let id = reply.ask.as_deref()?;
    let standing = calls.standing(id).unwrap_or(Standing::Checking);
    (has_alfonso && standing != Standing::Ended(Ended::Pruned)).then_some((id, standing))
}
