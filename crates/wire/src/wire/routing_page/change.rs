//! What one press asks routing to change, as it is sent.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{BelowBar, Number, PaidKey, Speed, Strategy};

/// Every change this page can send. The contract also has `account_order`,
/// `reset` and `quick_setup`. This version of the page has no control for
/// them, so there is no way to write one here. It shows the order of accounts
/// and leads to the setting in Advanced that changes it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    /// The score that counts as a difficulty of 100. None makes it follow
    /// the strongest model, which is sent as null.
    QualityScale {
        top_score: Option<Number>,
    },
    /// Whether a task may use a model or a plan's models.
    Rule {
        target: Target,
        task: String,
        state: RuleState,
    },
    TaskChoice {
        task: String,
        choice: TaskChoice,
    },
    /// The person's whole order for a task. Each entry is a `value` routing
    /// served, in the order's own entries or in the choices for the task.
    TaskOrder {
        task: String,
        order: Vec<String>,
    },
    BelowBar {
        task: String,
        action: BelowBar,
    },
    Speed {
        task: String,
        speed: Speed,
    },
    /// How much of a plan's quota for the week automatic work leaves free.
    KeepFree {
        plan: String,
        percent: Number,
    },
    /// How several sign-ins are used: by one plan, or by all of them, which
    /// is sent as a null plan.
    Strategy {
        plan: Option<String>,
        strategy: Strategy,
    },
    PaidAutomatic {
        plan: String,
        on: bool,
    },
    /// The answer whether tasks may use a paid key by themselves. Unlike
    /// [`Self::PaidAutomatic`], a no is saved too, though it changes no job:
    /// the question is then answered.
    PaidChoice {
        plan: String,
        on: bool,
    },
    /// When a key with a price per use takes a job by itself.
    PaidKeys {
        value: PaidKey,
    },
    PanelSeats {
        task: String,
        class: String,
        wanted: u32,
    },
}

/// What a rule is about: `{"model": id}` or `{"plan": id}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Model(String),
    Plan(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleState {
    Automatic,
    /// Only when somebody names the model.
    Named,
    Never,
    /// Takes away the model's own rule, so its plan's applies again.
    Inherit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskChoice {
    Automatic,
    Order,
}

/// A change routing offers beside a notice. It is sent back exactly as it
/// came, and can only come from a reply.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct SuggestedChange(Value);

impl SuggestedChange {
    /// The score it sets as a difficulty of 100, for the words on its
    /// button. None for any other change.
    pub fn top_score(&self) -> Option<Number> {
        if self.0.get("kind")?.as_str()? != "quality_scale" {
            return None;
        }
        Number::deserialize(self.0.get("top_score")?).ok()
    }
}
