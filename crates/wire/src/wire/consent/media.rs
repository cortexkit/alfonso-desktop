//! Spending Tracker's snapshot at filing time. The budget may have changed
//! since then; a later balance must never replace a term on this card.

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Request {
    pub request_id: String,
    pub workspace_id: Option<String>,
    pub media: Terms,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Terms {
    #[serde(rename = "use")]
    pub usage: String,
    pub kind: String,
    pub provider: String,
    pub model: String,
    pub output: String,
    pub currency: String,
    pub est_cost_nanos: u64,
    pub max_cost_nanos: Option<u64>,
    pub reason: Reason,
    pub rule_id: Option<String>,
    pub rule: Option<Rule>,
    pub allowances: Vec<Allowance>,
    pub limits: Vec<Limit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    DefaultAsk,
    RuleAsk,
    Allowance,
    Limit,
}

/// Each crossed limit names its own subject. In particular a sign-in or
/// a project cannot be inferred from the request's Alfonso.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Subject {
    pub scope: String,
    pub id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Rule {
    #[serde(flatten)]
    pub subject: Subject,
    pub covers: String,
    #[serde(flatten)]
    pub mode: Mode,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Mode {
    Ask,
    Limit {
        period: Period,
        limit_nanos: u64,
        spent_nanos: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Day,
    Month,
    Once,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Balance {
    #[serde(flatten)]
    pub subject: Subject,
    pub period: Period,
    pub limit_nanos: u64,
    pub remaining_nanos: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Allowance {
    pub rule_id: String,
    pub covers: String,
    #[serde(flatten)]
    pub balance: Balance,
}

impl Allowance {
    /// When an allowance triggers approval, the first crossing and the
    /// deciding rule describe the same balance at filing time. A later
    /// budget read cannot tell which balance triggered approval.
    fn matches_rule(&self, id: &str, rule: &Rule) -> bool {
        let Mode::Limit {
            period,
            limit_nanos,
            spent_nanos,
        } = rule.mode
        else {
            return false;
        };
        self.rule_id == id
            && self.covers == rule.covers
            && self.balance.subject == rule.subject
            && self.balance.period == period
            && self.balance.limit_nanos == limit_nanos
            && self.balance.remaining_nanos == limit_nanos.saturating_sub(spent_nanos)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Limit {
    #[serde(flatten)]
    pub balance: Balance,
    pub spent_nanos: u64,
    pub resets_at_ms: i64,
}

fn named(value: &str) -> bool {
    !value.trim().is_empty() && !value.contains(char::is_control)
}

impl Subject {
    fn valid(&self) -> bool {
        match self.scope.as_str() {
            "overall" => self.id.is_none(),
            "alfonso" | "project" | "workspace" | "sign_in" => {
                self.id.as_deref().is_some_and(named)
            }
            unknown => named(unknown),
        }
    }

    /// Project placement can change after the request. A workspace rule
    /// must refer to the workspace recorded on the request, not today's.
    fn valid_for(&self, request: &Request) -> bool {
        self.valid() && (self.scope != "workspace" || self.id == request.workspace_id)
    }
}

pub(super) fn read(scope: &Value) -> Option<Request> {
    let request = Request::deserialize(scope).ok()?;
    let m = &request.media;
    if !named(&request.request_id)
        || !scope.get("agent_id")?.as_str().is_some_and(named)
        || scope.get("limit").is_some()
        || scope
            .get("project_id")
            .is_some_and(|id| !id.is_null() && !id.as_str().is_some_and(named))
        || m.usage != "alfonso"
        || m.currency != "USD"
        || !named(&m.kind)
        || [&m.provider, &m.model]
            .iter()
            .any(|name| !named(name) || name.chars().count() > 256)
        || !named(&m.output)
        || m.output.chars().count() > 200
        || m.max_cost_nanos.is_some_and(|max| max < m.est_cost_nanos)
    {
        return None;
    }
    match (m.reason, &m.rule, m.rule_id.as_deref()) {
        (Reason::DefaultAsk, None, None) if m.allowances.is_empty() => {}
        (Reason::Limit, None, None) if m.allowances.is_empty() && !m.limits.is_empty() => {}
        (reason, Some(rule), Some(id))
            if named(id) && rule.subject.valid_for(&request) && named(&rule.covers) =>
        {
            match (reason, &rule.mode) {
                (Reason::RuleAsk, Mode::Ask) => {}
                (Reason::Allowance, _) if m.allowances.first()?.matches_rule(id, rule) => {}
                _ => return None,
            }
        }
        _ => return None,
    }
    if m.allowances.iter().any(|a| {
        !named(&a.rule_id)
            || !named(&a.covers)
            || !a.balance.subject.valid_for(&request)
            || a.balance.remaining_nanos > a.balance.limit_nanos
    }) || m.limits.iter().any(|l| {
        !l.balance.subject.valid()
            || l.balance.period == Period::Once
            || l.balance.remaining_nanos != l.balance.limit_nanos.saturating_sub(l.spent_nanos)
    }) {
        return None;
    }
    Some(request)
}
