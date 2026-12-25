//! The speed beside the model in a chat's message box: how fast that model
//! writes an answer, measured over every chat of the last hour on the
//! computer the chat runs on. It belongs to the model and its service
//! level, not to the chat.

use std::collections::HashMap;
use std::time::Duration;

use crate::panes::import049::thousands;
use crate::panes::stats::reads::Place;
use crate::wire::usage_speed::{Reply, Span};

/// How long after one question the next is asked while such a chat is in
/// sight.
pub const EVERY: Duration = Duration::from_secs(60);
/// How long an answer's speeds stand: the minute until the next question,
/// and two more in which every try may fail.
pub const KEPT: Duration = Duration::from_secs(180);

/// A model as its provider's catalog names it, at one service level.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Model {
    pub provider: String,
    pub model: String,
    /// None for the standard level.
    pub tier: Option<String>,
}

impl Model {
    /// None without both ids: a speed is never found by a name that only
    /// looks alike.
    pub fn new(provider: &str, model: &str, tier: Option<&str>) -> Option<Self> {
        let known = |id: &str| !id.is_empty();
        (known(provider) && known(model)).then(|| Self {
            provider: provider.into(),
            model: model.into(),
            tier: tier
                .filter(|tier| known(tier) && *tier != "standard")
                .map(str::to_owned),
        })
    }
}

/// A speed's words, by the computer it was measured on and the model.
pub type Speeds = HashMap<(Place, Model), Speed>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speed(String);

impl Speed {
    pub fn words(&self) -> String {
        format!("\u{b7} {} tok/s", self.0)
    }

    pub fn spoken(&self) -> String {
        format!("{} tokens per second", self.0)
    }
}

/// The speeds `reply` of the computer at `place` gives. A model with too few
/// measured answers has none, and neither has any while the Spending Tracker
/// isn't live.
pub fn speeds<'a>(
    place: &'a Place,
    reply: &'a Reply,
) -> impl Iterator<Item = ((Place, Model), Speed)> + 'a {
    let models = reply
        .window(Span::Hour)
        .filter(|_| reply.live)
        .map_or(&[][..], |window| &window.models);
    models.iter().filter_map(|row| {
        let speed = row
            .answer_tokens_per_second
            .filter(|speed| speed.is_finite() && *speed >= 0.)?;
        let model = Model::new(
            row.provider.as_deref()?,
            row.model.as_deref()?,
            row.service_tier.as_deref(),
        )?;
        Some((
            (place.clone(), model),
            Speed(thousands(speed.round() as u64)),
        ))
    })
}

/// What resting the pointer on the speed says. `computer` is a paired
/// computer's name, and none for this one.
pub fn help(model: &str, computer: Option<&str>) -> String {
    format!(
        "How fast {model} wrote in the last hour, over all chats on {}.",
        computer.unwrap_or("this computer")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::usage_speed::reply;

    fn of(bytes: &str) -> Speeds {
        speeds(&Place::Here, &reply(bytes.as_bytes()).unwrap()).collect()
    }

    /// Each speed is the one the recorded sample gives, whatever that is.
    #[test]
    fn a_model_has_the_speed_of_its_own_row_and_level() {
        let sample = fixture!("usage-speed-v1/reply-busy-hour.json");
        let read = reply(sample.as_bytes()).unwrap();
        let speeds = of(sample);
        let rows = &read.window(Span::Hour).unwrap().models;
        assert!(rows.iter().any(|row| row.service_tier.is_some()));
        for row in rows {
            let model = Model::new(
                row.provider.as_deref().unwrap(),
                row.model.as_deref().unwrap(),
                row.service_tier.as_deref(),
            );
            let shown = speeds.get(&(Place::Here, model.unwrap())).map(Speed::words);
            let expected = row
                .answer_tokens_per_second
                .map(|speed| format!("\u{b7} {} tok/s", thousands(speed.round() as u64)));
            assert_eq!(shown, expected, "{row:?}");
        }
        let measured = rows
            .iter()
            .filter(|row| row.answer_tokens_per_second.is_some())
            .count();
        assert!(0 < measured && measured < rows.len(), "the sample has both");
        assert_eq!(speeds.len(), measured);
    }

    #[test]
    fn there_is_none_with_too_few_answers_or_while_the_tracker_is_not_live() {
        // Just started, the sample measured too few answers of each model.
        assert!(of(fixture!("usage-speed-v1/reply-just-started.json")).is_empty());
        assert!(of(fixture!("usage-speed-v1/reply-not-live.json")).is_empty());
    }

    #[test]
    fn a_chat_takes_only_its_exact_model_and_level() {
        let standard = Model::new("openai", "gpt-6.2-sol", Some("standard"));
        assert_eq!(standard, Model::new("openai", "gpt-6.2-sol", None));
        assert_ne!(standard, Model::new("openai", "gpt-6.2-sol", Some("fast")));
        assert_ne!(standard, Model::new("openai-platform", "gpt-6.2-sol", None));
        assert_eq!(Model::new("", "gpt-6.2-sol", None), None);
        assert_eq!(Model::new("openai", "", None), None);
    }

    #[test]
    fn the_help_names_the_model_and_the_computer() {
        assert_eq!(
            help("Opus 5.6", None),
            "How fast Opus 5.6 wrote in the last hour, over all chats on this computer."
        );
        assert_eq!(
            help("Opus 5.6", Some("Mac mini")),
            "How fast Opus 5.6 wrote in the last hour, over all chats on Mac mini."
        );
    }
}
