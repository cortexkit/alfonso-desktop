//! What a module's notice to an agent is, and what its sender is called.

pub use alfonso_chat::notices::*;

/// The sending module in words: its name for the modules people know, else
/// its id as sent.
pub fn sender_words(sender: &str) -> String {
    crate::module_names::label(sender).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_people_know_is_named_and_another_shows_as_sent() {
        assert_eq!(sender_words("magic-context"), "Context and Memory Manager");
        assert_eq!(sender_words("prefrontal-core"), "Agent Coordination");
        assert_eq!(
            sender_words("prefrontal"),
            "Agent Coordination",
            "after the rename"
        );
        assert_eq!(sender_words("aft"), "Agent Foundational Toolkit");
        assert_eq!(sender_words("example-notifier"), "example-notifier");
    }
}
