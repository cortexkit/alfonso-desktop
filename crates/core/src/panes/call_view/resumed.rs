//! A web search resumed after the person approved its spending, as
//! `alfonso-chat` tells one, for a call the reader pins to its view.

use crate::wire::tool_display;

pub use alfonso_chat::resumed::*;

/// [`is_resumed`] for a call the reader pins to its view.
pub fn pinned(call: &tool_display::Call) -> bool {
    is_resumed(&call.pin, &call.input, &call.truncated_fields)
}
