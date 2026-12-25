use crate::wire::connectors::cost::{Allowance, Basis, Metadata, Setting, Source, Unit};

/// Input kept as typed even when it cannot yet be made into an allowance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllowanceInput {
    pub amount: String,
    pub unit: Unit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Default,
    PayPerUse(Option<AllowanceInput>),
    CoveredByPlan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proposal {
    Blocked(ProposalRefusal),
    Changed { removes_previous_allowance: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalRefusal {
    InvalidAmount,
    UnauthorizedUnit,
    Unchanged,
}

impl Choice {
    pub(super) fn seed(cost: &Metadata) -> Option<Self> {
        match cost {
            Metadata::Unknown
            | Metadata::Known {
                source: Source::Method | Source::Plan,
                allowance: None,
                ..
            } => Some(Self::Default),
            Metadata::Known {
                basis: Basis::MeteredApi,
                source: Source::Override,
                allowance,
            } => Some(Self::PayPerUse(allowance.as_ref().map(|allowance| {
                AllowanceInput {
                    amount: allowance.amount().into(),
                    unit: allowance.unit(),
                }
            }))),
            Metadata::Known {
                basis: Basis::SubscriptionIncluded,
                source: Source::Override,
                allowance: None,
            } => Some(Self::CoveredByPlan),
            _ => None,
        }
    }

    pub(super) fn evaluate(&self, seed: &Self, units: &[Unit]) -> Result<Setting, ProposalRefusal> {
        let allowance = if let Self::PayPerUse(Some(input)) = self {
            if !units.contains(&input.unit) {
                return Err(ProposalRefusal::UnauthorizedUnit);
            }
            Some(
                Allowance::new(&input.amount, input.unit)
                    .map_err(|_| ProposalRefusal::InvalidAmount)?,
            )
        } else {
            None
        };
        if self == seed {
            return Err(ProposalRefusal::Unchanged);
        }
        let basis = match self {
            Self::Default => None,
            Self::PayPerUse(_) => Some(Basis::MeteredApi),
            Self::CoveredByPlan => Some(Basis::SubscriptionIncluded),
        };
        Ok(Setting { basis, allowance })
    }

    /// The unit the allowance is counted in, if the choice has one.
    pub(super) fn unit(&self) -> Option<Unit> {
        match self {
            Self::PayPerUse(allowance) => allowance.as_ref().map(|input| input.unit),
            Self::Default | Self::CoveredByPlan => None,
        }
    }

    pub(super) fn has_allowance(&self) -> bool {
        matches!(self, Self::PayPerUse(Some(_)))
    }
}
