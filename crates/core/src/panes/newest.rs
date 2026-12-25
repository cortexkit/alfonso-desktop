//! The control returning the reader to the end of a conversation.

#[derive(Clone, Copy)]
pub enum Conversation {
    Chat,
    Room,
    Ask,
    /// The model's requests in a chat, which list the newest first.
    Requests,
}

impl Conversation {
    pub const fn jump_label(self) -> &'static str {
        match self {
            Self::Chat => "Jump to the newest message",
            Self::Room => "Jump to the newest post",
            Self::Ask => "Jump to the newest reply",
            Self::Requests => "Jump to the newest request",
        }
    }

    /// The newest stands above what is in sight, not below it.
    pub const fn newest_first(self) -> bool {
        matches!(self, Self::Requests)
    }
}

/// Show the control only once the viewport is known to be above its end.
pub fn offered(at_end: Option<bool>) -> bool {
    at_end == Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_measured_viewport_above_the_end_offers_the_jump() {
        assert!(offered(Some(false)));
        assert!(!offered(Some(true)));
        assert!(!offered(None));
    }
}
