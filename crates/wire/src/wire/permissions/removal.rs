//! A removal's answers, computer by computer, kept across reads. Each read
//! of a removal lists every computer's latest answer it holds, but reads
//! can arrive out of order and a computer can answer twice, so an answer
//! replaces the one held only when it is newer by the computer's own
//! `revision`. Nothing else orders them: not the grant's revision, not the
//! answer's time, not when the list was read.

use std::collections::{BTreeMap, BTreeSet};

use super::{Computer, Record, Removal, State};

/// One removal's answers, from the reads that showed it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// The removal's record, bound by the first read that names one.
    record: Option<Record>,
    answers: BTreeMap<String, Answer>,
    /// Every computer of the removal confirmed it. Once reached, later
    /// reads change nothing: a removal never comes undone.
    complete: bool,
}

/// One computer's answer to the removal, as held.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Answer {
    state: State,
    revision: Option<u64>,
    result_at_ms: Option<i64>,
    /// Two answers with the same revision disagreed, so neither is
    /// believed until a newer one arrives.
    conflict: bool,
}

impl Answer {
    fn of(computer: &Computer) -> Self {
        Self {
            state: computer.state.clone(),
            revision: computer.revision,
            result_at_ms: computer.result_at_ms,
            conflict: false,
        }
    }
}

/// A read named a removal record other than the one already bound: it is
/// another removal, which inherits nothing from this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OtherRecord;

/// What one computer's removal has come to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalWord {
    /// Not confirmed yet: no answer, an answer other than applied or
    /// refused, answers that disagree, or no removal record yet.
    Pending,
    Refused,
    /// Applied, under the removal's record.
    Removed,
}

impl Progress {
    /// Takes in one read of the removal. `frozen` is the set of computers
    /// the removal is for, fixed when it was first asked for or seen. The
    /// removal completes only when this read reports it complete, lists
    /// exactly that set, and every computer's held answer is applied under
    /// the record. Returns whether anything held changed.
    pub fn fold(
        &mut self,
        removal: &Removal,
        frozen: &BTreeSet<String>,
    ) -> Result<bool, OtherRecord> {
        if let (Some(held), Some(read)) = (&self.record, &removal.record)
            && held != read
        {
            return Err(OtherRecord);
        }
        if self.complete {
            return Ok(false);
        }
        let mut changed = false;
        if self.record.is_none() && removal.record.is_some() {
            // Answers seen before the record carry into it.
            self.record.clone_from(&removal.record);
            changed = true;
        }
        for computer in &removal.computers {
            changed |= self.answer(computer);
        }
        let listed: BTreeSet<&str> = removal
            .computers
            .iter()
            .map(|c| c.machine_id.as_str())
            .collect();
        if removal.complete
            && self.record.is_some()
            && !frozen.is_empty()
            && listed == frozen.iter().map(String::as_str).collect()
            && frozen
                .iter()
                .all(|machine| self.word(machine) == RemovalWord::Removed)
        {
            self.complete = true;
            changed = true;
        }
        Ok(changed)
    }

    /// Weighs one computer's answer against the one held, by revision.
    fn answer(&mut self, computer: &Computer) -> bool {
        let Some(held) = self.answers.get_mut(&computer.machine_id) else {
            self.answers
                .insert(computer.machine_id.clone(), Answer::of(computer));
            return true;
        };
        let replace = match (held.revision, computer.revision) {
            (None, _) => true,
            (Some(held), Some(read)) => read > held,
            // A missing revision after a numbered one is older news, and
            // gives no new answer time.
            (Some(_), None) => false,
        };
        let answer = Answer::of(computer);
        if replace {
            let changed = *held != answer;
            *held = answer;
            changed
        } else if held.revision == answer.revision && held.state != answer.state && !held.conflict {
            held.conflict = true;
            true
        } else {
            false
        }
    }

    /// The removal's record, once a read named one.
    pub fn record(&self) -> Option<&Record> {
        self.record.as_ref()
    }

    /// Whether every computer of the removal confirmed it.
    pub fn complete(&self) -> bool {
        self.complete
    }

    /// What `machine`'s removal has come to.
    pub fn word(&self, machine: &str) -> RemovalWord {
        match self.answers.get(machine) {
            Some(answer) if answer.conflict => RemovalWord::Pending,
            Some(answer) if answer.state == State::Refused => RemovalWord::Refused,
            Some(answer) if answer.state == State::Applied && self.record.is_some() => {
                RemovalWord::Removed
            }
            _ => RemovalWord::Pending,
        }
    }

    /// When `machine` gave the answer held, as it reports it; none when it
    /// reports no time, or its answers disagree.
    pub fn answered_at(&self, machine: &str) -> Option<i64> {
        self.answers
            .get(machine)
            .filter(|answer| !answer.conflict)
            .and_then(|answer| answer.result_at_ms)
            .filter(|at| *at > 0)
    }
}

#[cfg(test)]
mod tests;
