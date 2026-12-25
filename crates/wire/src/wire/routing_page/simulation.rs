//! What `route.settings_simulate` answers: which model would get one job of
//! a given difficulty, why, and the map of every difficulty.

use serde::Deserialize;

use super::values::present;
use super::{Added, Base, Billing, Catalog, NoPick, Number, QuotaReason, Why};

/// The answer for one task and one difficulty. Its base and catalog are the
/// ones it was worked out from, to tell it from an answer about settings
/// the page no longer shows.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Simulation {
    pub base: Base,
    pub catalog: Catalog,
    pub applies: Applies,
    /// Who gets the job. None when nobody does.
    #[serde(deserialize_with = "present")]
    pub pick: Option<Pick>,
    /// Why nobody does.
    pub refused: Option<Refusal>,
    /// Who would be asked after the pick, in order.
    pub next: Vec<Next>,
    /// Who gets the job once the picked plan is out of quota. Null beside a
    /// pick means nobody does, and the job stops.
    #[serde(default)]
    pub if_plan_runs_out: Added<RunsOut>,
    pub candidates: Vec<Candidate>,
    /// None when the difficulty doesn't matter for this task.
    pub map: Option<Map>,
}

/// Whether the reasoning (`iq`) and the judgment (`eq`) asked for can change
/// who gets the job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Applies {
    pub iq: bool,
    pub eq: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Pick {
    pub model: String,
    pub variant: Option<String>,
    pub plan: String,
    pub account: Option<PickAccount>,
    pub billing: Billing,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PickAccount {
    pub account_id: Option<String>,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Refusal {
    pub code: NoPick,
    /// When the first model that could take the job has quota again, given
    /// only with `out_of_quota` and only where routing knows the time.
    pub resets_at_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Next {
    pub model: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RunsOut {
    pub model: String,
    pub variant: Option<String>,
    pub plan: String,
}

/// One model that was weighed for the job.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Candidate {
    pub model: String,
    pub iq: Check,
    pub eq: Check,
    pub quota: Quota,
    /// Its cost against the dearest candidate's, from 0 to 1. None when a
    /// price isn't known. Never an amount of money.
    pub cost_share: Option<f64>,
    pub stronger_than_needed: bool,
}

/// Whether a model is good enough in one of the two scores, and up to which
/// difficulty it is.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Check {
    pub ok: bool,
    pub reach: Option<Number>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Quota {
    pub ok: bool,
    pub reason: Option<QuotaReason>,
}

/// Who gets the job at every point of the two scales. A reply whose cells
/// don't fit its scales or its models is refused.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "ServedMap")]
pub struct Map {
    iq: Vec<Number>,
    eq: Vec<Number>,
    models: Vec<String>,
    cells: Vec<Vec<Option<usize>>>,
}

impl Map {
    /// The difficulty in reasoning that each column stands for.
    pub fn iq(&self) -> &[Number] {
        &self.iq
    }

    /// The difficulty in judgment that each row stands for.
    pub fn eq(&self) -> &[Number] {
        &self.eq
    }

    /// Every model in the map, each once.
    pub fn models(&self) -> &[String] {
        &self.models
    }

    /// Which of [`Self::models`] gets the job at one point. None when no
    /// model does, and outside the map.
    pub fn at(&self, eq_row: usize, iq_column: usize) -> Option<usize> {
        *self.cells.get(eq_row)?.get(iq_column)?
    }
}

#[derive(Deserialize)]
struct ServedMap {
    iq: Vec<Number>,
    eq: Vec<Number>,
    models: Vec<String>,
    cells: Vec<Vec<Option<usize>>>,
}

impl TryFrom<ServedMap> for Map {
    type Error = &'static str;

    fn try_from(served: ServedMap) -> Result<Self, Self::Error> {
        let ServedMap {
            iq,
            eq,
            models,
            cells,
        } = served;
        if cells.len() != eq.len() || cells.iter().any(|row| row.len() != iq.len()) {
            return Err("the map's cells don't fit its scales");
        }
        if cells
            .iter()
            .flatten()
            .flatten()
            .any(|&model| model >= models.len())
        {
            return Err("the map names a model it doesn't list");
        }
        Ok(Self {
            iq,
            eq,
            models,
            cells,
        })
    }
}
