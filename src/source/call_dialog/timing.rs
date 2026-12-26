use alfonso_core::wire::{Op, tool_display::Read};
use rune::Tx;

const SLOW: f64 = 0.150;

#[derive(Clone, Copy)]
pub(super) enum Cost {
    Cache,
    Read(f64),
    Pending,
}

#[derive(Default)]
pub(super) struct Measurements(Vec<(Op, Cost)>);

impl Measurements {
    pub(super) fn set(&mut self, op: Op, cost: Cost) {
        if let Some((_, held)) = self.0.iter_mut().find(|(known, _)| op == *known) {
            *held = cost;
        } else {
            self.0.push((op, cost));
        }
    }

    /// The cost of one of the reads of a call's page. What is never asked for has
    /// none.
    pub(super) fn page(&mut self, read: &Read, cost: Cost) {
        if let Some((op, _)) = read.request() {
            self.set(op, cost);
        }
    }
}

pub(crate) struct Visit {
    started: f64,
    kind: &'static str,
    progress: bool,
    held: bool,
}

impl Visit {
    pub(crate) fn new(started: f64, kind: &'static str, held: bool) -> Self {
        Self {
            started,
            kind,
            progress: false,
            held,
        }
    }

    pub(crate) fn progress(&self) -> bool {
        self.progress
    }

    pub(super) fn wait(&mut self, tx: &mut Tx) -> bool {
        if self.progress {
            return false;
        }
        let deadline = self.started + SLOW;
        if tx.clock() < deadline {
            tx.wake_at(deadline);
            return false;
        }
        self.progress = true;
        true
    }

    fn line(&self, ready: f64, reads: &Measurements, context: Option<Cost>) -> Option<String> {
        let elapsed = ready - self.started;
        if elapsed <= SLOW {
            return None;
        }
        let reads = reads
            .0
            .iter()
            .map(|(op, cost)| (*op, Some(*cost)))
            .chain(std::iter::once((Op::OccipitalRequestContext, context)))
            .map(|(op, cost)| {
                let took = match cost {
                    Some(Cost::Cache) => "cache".to_owned(),
                    Some(Cost::Read(seconds)) => format!("{:.0} ms", seconds.max(0.) * 1000.),
                    Some(Cost::Pending) | None => "pending".to_owned(),
                };
                format!("{}/{} {took}", op.module(), op.name())
            })
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!(
            "call dialog: {} took {:.0} ms ({}; {reads})",
            self.kind,
            elapsed * 1000.,
            if self.held {
                "drawn from held data"
            } else {
                "waited on reads"
            },
        ))
    }

    pub(super) fn finish(self, ready: f64, reads: &Measurements, context: Option<Cost>) {
        if let Some(line) = self.line(ready, reads, context) {
            alfonso_core::log_line!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_step_logs_total_and_each_read_with_a_held_clock() {
        let visit = Visit::new(1.0, "step", false);
        let mut reads = Measurements::default();
        reads.set(Op::OccipitalTranscriptPage, Cost::Cache);
        reads.set(Op::OccipitalToolViews, Cost::Read(0.030));
        reads.set(Op::OccipitalToolTemplate, Cost::Cache);
        reads.set(Op::OccipitalToolDetail, Cost::Read(0.115));
        assert!(visit.line(1.149, &reads, None).is_none());
        let line = visit.line(1.210, &reads, None).unwrap();
        for (op, took) in [
            (Op::OccipitalTranscriptPage, "cache"),
            (Op::OccipitalToolViews, "30 ms"),
            (Op::OccipitalToolTemplate, "cache"),
            (Op::OccipitalToolDetail, "115 ms"),
            (Op::OccipitalRequestContext, "pending"),
        ] {
            assert!(
                line.contains(&format!("{}/{} {took}", op.module(), op.name())),
                "{line}"
            );
        }
        assert!(line.starts_with("call dialog: step took 210 ms"), "{line}");
        visit.finish(1.210, &reads, None);
    }
}
