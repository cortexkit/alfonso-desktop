//! Which setting a change writes. Two controls that write the same setting
//! are one control here, whichever tab, task page or window they stand in.

use crate::wire::routing_page::{AskedChange, Change, Number, Page, Target};

/// One setting of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    /// The score that counts as a difficulty of 100: its slider, its marks,
    /// the switch that follows the strongest model, and the button of a
    /// notice that offers a score.
    QualityScale,
    /// Whether a task may use a model or a plan's models.
    Rule {
        target: Target,
        task: String,
    },
    /// Whether a task's model is picked automatically or by its order.
    Choice(String),
    /// A task's whole order: its moves, removals, thinking levels and
    /// additions.
    Order(String),
    BelowBar(String),
    Speed(String),
    /// How much automatic work leaves free, by plan.
    KeepFree(String),
    /// How several sign-ins are used: by one plan, or, without a plan, by
    /// all that have no strategy of their own.
    Strategy(Option<String>),
    PaidAutomatic(String),
    /// When a key with a price per use takes a job by itself.
    PaidKeys,
    Seats {
        task: String,
        class: String,
    },
    /// Every change a notice offers that this app can't read.
    Offered,
}

impl Control {
    /// The setting `change` writes.
    pub fn of(change: &AskedChange) -> Self {
        let change = match change {
            AskedChange::Own(change) => change,
            AskedChange::Suggested(offered) if offered.top_score().is_some() => {
                return Self::QualityScale;
            }
            AskedChange::Suggested(_) => return Self::Offered,
        };
        match change {
            Change::QualityScale { .. } => Self::QualityScale,
            Change::Rule { target, task, .. } => Self::Rule {
                target: target.clone(),
                task: task.clone(),
            },
            Change::TaskChoice { task, .. } => Self::Choice(task.clone()),
            Change::TaskOrder { task, .. } => Self::Order(task.clone()),
            Change::BelowBar { task, .. } => Self::BelowBar(task.clone()),
            Change::Speed { task, .. } => Self::Speed(task.clone()),
            Change::KeepFree { plan, .. } => Self::KeepFree(plan.clone()),
            Change::Strategy { plan, .. } => Self::Strategy(plan.clone()),
            // The plan's switch and the answer to the question about it set
            // the same thing.
            Change::PaidAutomatic { plan, .. } | Change::PaidChoice { plan, .. } => {
                Self::PaidAutomatic(plan.clone())
            }
            Change::PaidKeys { .. } => Self::PaidKeys,
            Change::PanelSeats { task, class, .. } => Self::Seats {
                task: task.clone(),
                class: class.clone(),
            },
        }
    }

    /// Whether it is one of the two sliders, which keep taking input while
    /// an earlier value of theirs waits for its reply.
    pub(super) fn is_slider(&self) -> bool {
        matches!(self, Self::QualityScale | Self::KeepFree(_))
    }
}

/// A setting the person can drag to a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slider {
    QualityScale,
    /// How much automatic work leaves free, by plan.
    KeepFree(String),
}

impl Slider {
    /// The change that sets the slider to `value`.
    pub(super) fn change(&self, value: Number) -> AskedChange {
        AskedChange::Own(match self {
            Self::QualityScale => Change::QualityScale {
                top_score: Some(value),
            },
            Self::KeepFree(plan) => Change::KeepFree {
                plan: plan.clone(),
                percent: value,
            },
        })
    }

    /// The change that would give the slider the value `page` shows. It is
    /// only for showing that value again, and is never sent.
    pub(super) fn on(&self, page: &Page) -> Option<AskedChange> {
        match self {
            Self::QualityScale => Some(AskedChange::Own(Change::QualityScale {
                top_score: page.quality_scale.top_score.value,
            })),
            Self::KeepFree(id) => {
                let plan = page.plans.iter().find(|plan| plan.id == *id)?;
                Some(self.change(plan.keep_free_percent.as_ref()?.value))
            }
        }
    }
}
