//! What a press on a reply to an ask opens, from what this computer has read
//! of the asks.

use super::items::AskReplyCard;

/// The ask this reply can open and what is already known about its ending.
pub(super) fn reply_target<'a>(
    reply: &'a AskReplyCard,
    has_alfonso: bool,
    calls: &'a alfonso_core::wire::ask_calls::AskCalls,
) -> Option<(&'a str, Option<&'a alfonso_core::wire::ask_calls::Ended>)> {
    use alfonso_core::wire::ask_calls::Ended;
    let id = reply.ask.as_deref()?;
    let ending = calls.ending(id);
    (has_alfonso && !matches!(ending, Some(Ended::Pruned))).then_some((id, ending))
}
