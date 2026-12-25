//! The timeline pane: what an Alfonso did, newest first.
//!
//! The compact latest event and the full list in read order.

use crate::model::{Event, Model, Source, ago};
use crate::panes::empty::Empty;

pub const CAPTION: &str = "Timeline";
const NOTHING: &str = "Nothing yet.";

/// A live timeline that hasn't been read must not look like an empty one.
pub fn events_for<'a>(model: &'a Model, agent: &str) -> Option<&'a [Event]> {
    match model.timeline.get(agent) {
        Some(events) => Some(events),
        None if model.source == Source::Sample => Some(&[]),
        None => None,
    }
}

pub fn is_strip(height: f32) -> bool {
    height < 84.
}

pub fn strip_words(events: &[Event], now: i64) -> String {
    events.first().map_or_else(
        || NOTHING.to_string(),
        |event| format!("{} · {}", ago(now, event.at), event.text),
    )
}

/// What the list of the Alfonso called `name` says while it holds no
/// event, with the strip's sentence as its one line.
pub fn empty_list(events: &[Event], name: &str) -> Option<Empty> {
    events.is_empty().then(|| {
        Empty::new(
            "Nothing yet",
            format!("What {name} does shows here as it happens."),
            NOTHING,
        )
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Ask,
    Status,
    Other,
}

pub struct Row<'a> {
    pub age: String,
    pub mark: Mark,
    pub text: &'a str,
}

/// The model's first event is the latest. Keep the order of the read.
pub fn rows(events: &[Event], now: i64) -> impl Iterator<Item = Row<'_>> {
    events.iter().map(move |event| Row {
        age: ago(now, event.at),
        mark: match event.kind.as_str() {
            "ask" => Mark::Ask,
            "status" => Mark::Status,
            _ => Mark::Other,
        },
        text: &event.text,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn strip_starts_below_84_points_regardless_of_width() {
        assert!(is_strip(83.9));
        assert!(is_strip(83.9));
        assert!(!is_strip(84.));
        assert!(!is_strip(520.));
        assert!(!None::<[f32; 2]>.is_some_and(|[_, height]| is_strip(height)));
    }

    #[test]
    fn strip_uses_the_first_event_in_model_order_or_the_empty_note() {
        let first = Event {
            at: 0,
            kind: "status".into(),
            text: "Started.".into(),
        };
        let second = Event {
            at: 60_000,
            kind: "ask".into(),
            text: "Asked a question.".into(),
        };
        assert_eq!(strip_words(&[first, second], 120_000), "2m · Started.");
        assert_eq!(strip_words(&[], 0), "Nothing yet.");
        assert_eq!(
            empty_list(&[], "Fonso"),
            Some(Empty::new(
                "Nothing yet",
                "What Fonso does shows here as it happens.",
                "Nothing yet.",
            ))
        );
    }

    #[test]
    fn an_unread_live_timeline_is_not_an_empty_read() {
        let mut model = Model::live(0, Vec::new(), HashMap::new());
        assert!(events_for(&model, "missing").is_none());
        model.timeline.insert("read".into(), Vec::new());
        assert_eq!(events_for(&model, "read"), Some([].as_slice()));
        assert_eq!(
            events_for(&Model::sample(0), "missing"),
            Some([].as_slice())
        );
    }

    #[test]
    fn only_asks_and_status_have_a_stronger_dot() {
        let events = ["ask", "status", "board", "work", "commit", "unknown"].map(|kind| Event {
            at: 0,
            kind: kind.into(),
            text: kind.into(),
        });
        let shown: Vec<_> = rows(&events, 120_000)
            .map(|row| (row.text, row.age, row.mark))
            .collect();
        assert_eq!(
            shown.iter().map(|(text, _, _)| *text).collect::<Vec<_>>(),
            ["ask", "status", "board", "work", "commit", "unknown"]
        );
        assert!(shown.iter().all(|(_, age, _)| age == "2m"));
        assert_eq!(
            shown.iter().map(|(_, _, mark)| *mark).collect::<Vec<_>>(),
            [
                Mark::Ask,
                Mark::Status,
                Mark::Other,
                Mark::Other,
                Mark::Other,
                Mark::Other
            ]
        );
        assert_eq!(empty_list(&events, "Fonso"), None);
        assert_eq!(
            empty_list(&[], "Fonso").map(|empty| empty.short),
            Some("Nothing yet.".into())
        );
    }
}
