//! Prefrontal's scores for delivered work, grouped by scorer and worker.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, full_read_options, out_of_reach, request};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Request<'a> {
    pub from_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iq_max: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iq_min: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<&'a str>,
    pub split_effort: bool,
    pub to_ms: i64,
}

impl Request<'_> {
    pub fn body(&self) -> Vec<u8> {
        request(Op::CoreWorkScoreReport, self).2
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Model {
    pub provider: Option<String>,
    pub model: String,
    pub variant: Option<String>,
}

impl Model {
    pub fn unknown(&self) -> bool {
        self.provider.is_none() && self.model == "unknown"
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Row {
    pub scorer: Model,
    pub worker: Model,
    pub count: u64,
    pub rejected: u64,
    pub min: u32,
    pub max: u32,
    pub median: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub rows: Vec<Row>,
    pub scored_total: u64,
    pub unknown_iq_count: u64,
    pub unknown_scorer_count: u64,
    pub unknown_worker_count: u64,
}

pub const TOO_LONG: &str = "Scores cover at most 366 days. Pick a shorter range.";
const UNAVAILABLE: &str = concat!(
    crate::module_name!(PREFRONTAL),
    " couldn’t give the scores."
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    TooLong,
    Refused(String),
    Unreadable,
    Unanswered(String),
}

impl Failure {
    fn refused(code: &str, message: &str) -> Self {
        let words = super::read_refusal("prefrontal", "the scores", code, message, false, None);
        if code == "score_report_window_too_large" {
            Self::TooLong
        } else {
            Self::Refused(words)
        }
    }

    pub fn words(&self) -> &str {
        match self {
            Self::TooLong => TOO_LONG,
            Self::Unreadable => UNAVAILABLE,
            Self::Refused(words) | Self::Unanswered(words) => words,
        }
    }
}

/// Successes are wrapped in `result`. Recorded refusals are the error frame's body.
pub fn report(body: &[u8]) -> Result<Report, Failure> {
    #[derive(Deserialize)]
    struct Answer {
        rows: Vec<Value>,
        scored_total: u64,
        // Older producers don't report exclusions; their replies have no count to show.
        #[serde(default)]
        unknown_iq_count: u64,
        unknown_scorer_count: u64,
        unknown_worker_count: u64,
    }
    #[derive(Deserialize)]
    struct Refusal {
        code: String,
        #[serde(default)]
        message: String,
    }
    let answer: Answer = match super::decode(body) {
        Ok(answer) => answer,
        Err(error) => {
            if let Ok(refusal) = serde_json::from_slice::<Refusal>(body) {
                return Err(Failure::refused(&refusal.code, &refusal.message));
            }
            crate::log_line!("work.score_report: unreadable answer: {error}");
            return Err(Failure::Unreadable);
        }
    };
    let rows = answer
        .rows
        .into_iter()
        .filter_map(|row| match serde_json::from_value(row) {
            Ok(row) => Some(row),
            Err(error) => {
                crate::log_line!("work.score_report: skipping unreadable row: {error}");
                None
            }
        })
        .collect();
    Ok(Report {
        rows,
        scored_total: answer.scored_total,
        unknown_iq_count: answer.unknown_iq_count,
        unknown_scorer_count: answer.unknown_scorer_count,
        unknown_worker_count: answer.unknown_worker_count,
    })
}

pub async fn read(consumer: &SubcConsumer, ask: Request<'_>) -> Result<Report, Failure> {
    let (target, identity, body) = request(Op::CoreWorkScoreReport, &ask);
    match super::call(consumer, target, identity, body, full_read_options()).await {
        Ok(bytes) => report(&bytes),
        Err(CallError::Module(refusal)) => Err(Failure::refused(&refusal.code, &refusal.message)),
        Err(error) => Err(Failure::Unanswered(out_of_reach("prefrontal", &error))),
    }
}

#[cfg(test)]
mod tests;
