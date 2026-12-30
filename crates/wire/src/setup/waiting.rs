//! Work a part allows to finish its current step during an upgrade.

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Waiting {
    pub part: String,
    pub module_id: String,
    pub ends_in_ms: u64,
    /// An older part can take time to drain without reporting the work it is doing.
    pub waiting: Option<Vec<Work>>,
    /// The number of entries the report did not have room for.
    pub more: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Work {
    pub kind: String,
    /// Not all work reports a phase. Unknown phases are also valid.
    pub phase: Option<String>,
    pub since_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{Event, decode_line};

    #[test]
    fn setup_upgrade_drain_replays_the_producer_lines() {
        let stream = include_str!("../../../../fixtures/drain-wait-v1/upgrade-wait.jsonl");
        let mut lines = stream
            .lines()
            .map(|line| decode_line(line.as_bytes()).unwrap());
        let first = lines.next().unwrap();
        let second = lines.next().unwrap();
        let (Event::Waiting(first), Event::Waiting(second)) = (first.event, second.event) else {
            panic!("expected two waiting reports");
        };
        assert_eq!(first.module_id, "example-runner");
        assert_eq!(first.part, "example-runner");
        assert_eq!(
            first.waiting.unwrap(),
            [Work {
                kind: "consultation".into(),
                phase: Some("answer".into()),
                since_ms: 542_000
            }]
        );
        assert_eq!(first.ends_in_ms - second.ends_in_ms, 10_000);
        assert_eq!(second.waiting.unwrap()[0].since_ms, 552_000);
        assert!(
            matches!(lines.next().unwrap().event, Event::WaitingOver { module_id } if module_id == "example-runner")
        );
        assert!(
            matches!(lines.next().unwrap().event, Event::Part(part) if part.component == "example-runner")
        );
        assert!(lines.next().is_none());
    }
}
