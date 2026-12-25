//! What a person can choose for a model beside the model itself, in words.

/// A row of choices below the list, for the picked model.
#[derive(Clone, Copy)]
pub enum Options {
    /// The model's reasoning efforts.
    Effort,
    /// The model's speeds, if it offers more than one.
    Speed,
}

impl Options {
    /// The heading over the row and its spoken label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Effort => "Effort",
            Self::Speed => "Service level",
        }
    }

    /// Priority changes the queue, not how fast the model writes.
    /// Routing can add another level before the app knows its meaning.
    pub fn explanation(self, option: &str) -> Option<&'static str> {
        if !matches!(self, Self::Speed) {
            return None;
        }
        Some(match option {
            "standard" => "The usual speed and price. Always the default.",
            "fast" => "Faster replies at a higher price.",
            "ultrafast" => "The fastest replies at a higher price.",
            "priority" => "Pay more to go ahead of standard requests when the service is busy.",
            "flex" => "Pay less. Replies may take longer to start or finish.",
            "spot" => "Pay less. The service may refuse the request or stop it mid-reply.",
            _ => return None,
        })
    }

    /// The visible and spoken words for one option.
    pub fn words(self, option: &str) -> String {
        if matches!(self, Self::Effort) && option == "xhigh" {
            return "Extra high".into();
        }
        let mut chars = option.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(chars).collect()
        })
    }
}
