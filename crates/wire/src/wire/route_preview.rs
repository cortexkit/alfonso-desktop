//! Settings’ on-demand model preview. `route.what_if` evaluates a typical task
//! against saved rules. It neither requests a model run nor chooses a sign-in.

use serde::{Deserialize, Serialize};
use subc_client_rs::SubcConsumer;

use super::{Op, call_options, call_routing, decode, head_model::Billing};

/// One task Routing serves, by its exact id and the title its module
/// declared for exactly that id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    /// None when no module declared a title for this exact id: a dotted
    /// child never takes its parent's title, and a task named only in the
    /// person's settings has none.
    pub title: Option<String>,
}

/// The longest title Routing accepts from a module, in characters.
const TITLE_MAX: usize = 60;

/// Routing accepts a title of one line of 1 to 60 characters and ignores a
/// module's whole declaration otherwise, so a reply carrying any other
/// title isn't one Routing sent as it says it does.
fn valid_title(title: &str) -> bool {
    let one_line = !title
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'));
    one_line && !title.trim().is_empty() && title.chars().count() <= TITLE_MAX
}

/// A reply's optional title, refused when it is there but not one Routing
/// would send.
fn checked_title(title: Option<String>) -> Result<Option<String>, String> {
    match title {
        Some(title) if !valid_title(&title) => Err("an invalid Routing task title".into()),
        title => Ok(title),
    }
}

/// Only Routing knows which tasks are valid, including tasks named in the
/// person's settings but not declared by a running module.
pub async fn tasks(consumer: &SubcConsumer) -> Result<Vec<Task>, String> {
    let bytes = call_routing(
        consumer,
        Op::RoutingDescribe,
        &serde_json::json!({}),
        call_options(),
    )
    .await
    .map_err(|error| error.to_string())?;
    decode_tasks(&bytes)
}

/// Routing's task list in a `role.describe` reply. Public so a window test
/// can play a recorded reply through the same decoder.
pub fn decode_tasks(bytes: &[u8]) -> Result<Vec<Task>, String> {
    #[derive(Deserialize)]
    struct Tasks {
        consumers: Vec<serde_json::Value>,
    }
    #[derive(Deserialize)]
    struct Titled {
        /// Routing leaves `title` out when no module declared one for this
        /// exact id. Absent means undeclared, never an empty title.
        #[serde(default)]
        title: Option<String>,
    }
    let tasks: Tasks =
        decode(bytes).map_err(|e| format!("an unreadable Routing task list: {e}"))?;
    let listed = tasks.consumers.len();
    let mut rows = Vec::with_capacity(listed);
    for row in tasks.consumers {
        let Some(id) = row["id"].as_str().filter(|id| !id.trim().is_empty()) else {
            log_line!("routing: skipped an unreadable task name");
            continue;
        };
        let id = id.to_owned();
        // Like an unreadable name, a title Routing would never send leaves
        // out only its own task: the rest of the list still shows.
        let title = serde_json::from_value::<Titled>(row)
            .ok()
            .and_then(|Titled { title }| checked_title(title).ok());
        let Some(title) = title else {
            log_line!("routing: skipped a task with an unreadable title");
            continue;
        };
        rows.push(Task { id, title });
    }
    if rows.is_empty() && listed > 0 {
        return Err("no Routing task names could be read".into());
    }
    rows.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if rows.windows(2).any(|pair| pair[0].id == pair[1].id) {
        return Err("a repeated Routing task name".into());
    }
    Ok(rows)
}

/// A page asks about exactly one reasoning level at a time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Query {
    pub consumer: String,
    pub iqs: [u8; 1],
    /// Omit this to use the task's default. An explicit zero overrides it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eq: Option<u8>,
}

/// Only the decision matters to this page, not the accounts and concurrency
/// details that accompany it.
#[derive(Debug, Deserialize)]
struct Answer {
    consumer: String,
    /// Routing puts the title beside `consumer` only when a module declared
    /// one for exactly that task. Absent means undeclared, never empty.
    #[serde(default)]
    title: Option<String>,
    results: [Decision; 1],
}

#[derive(Debug, Deserialize)]
pub struct Decision {
    /// The title Routing gave the task checked, from beside `consumer` in
    /// the reply. Kept for what the page may show; the task is identified
    /// by its id, and a title may change between reads.
    #[serde(skip)]
    pub title: Option<String>,
    iq: f64,
    /// A null pick means no selection. A missing field isn't that answer.
    #[serde(deserialize_with = "Option::deserialize")]
    pub pick: Option<Pick>,
    /// Only present when Routing couldn't select a model.
    pub refusal: Option<Refusal>,
    pub adequate: Vec<Candidate>,
    pub excluded: Vec<Excluded>,
}

#[derive(Debug, Deserialize)]
pub struct Refusal {
    pub code: String,
}

impl Decision {
    /// The pick carries its own estimate, but only the corresponding
    /// candidate supplies its unit. A model chosen by a configured order
    /// can be absent from the ranking altogether.
    pub fn picked_cost_usd(&self) -> Option<f64> {
        let pick = self.pick.as_ref()?;
        let mut matches = self.adequate.iter().filter(|row| row.route == pick.route);
        let candidate = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        candidate.task_price(pick.cost_usd)
    }
}

#[derive(Debug, Deserialize)]
pub struct Pick {
    pub route: String,
    cost_usd: Option<f64>,
    /// Older previews don't identify the billing class.
    #[serde(default)]
    pub billing: Billing,
    /// Some models do not have a selectable effort.
    pub variant: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Candidate {
    pub route: String,
    /// A price, even zero, doesn't identify how this model is billed.
    #[serde(default)]
    pub billing: Billing,
    /// A comparison can use a rate rather than a cost for a whole task.
    task_pricing: Option<Pricing>,
    cost_usd: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pricing {
    /// A rate without a unit cannot establish a price per task.
    price_unit: Option<String>,
}

impl Candidate {
    /// A missing estimate is not a zero charge or proof of a subscription.
    pub fn typical_cost_usd(&self) -> Option<f64> {
        self.task_price(self.cost_usd)
    }

    fn task_price(&self, cost: Option<f64>) -> Option<f64> {
        let cost = cost?;
        (self.task_pricing.as_ref()?.price_unit.as_deref()? == "task"
            && cost.is_finite()
            && cost >= 0.)
            .then_some(cost)
    }
}

#[derive(Debug, Deserialize)]
pub struct Excluded {
    pub route: String,
    pub reason: String,
    /// Only a policy exclusion identifies a rule. The reason is never a path.
    pub setting: Option<String>,
}

impl Excluded {
    /// Preserve the producer's JSON pointer, including escaped model ids.
    /// Built-in and unknown rules have no address. The editor must still
    /// find exactly one field at this address before offering a link.
    pub fn rule_pointer(&self) -> Option<&str> {
        let pointer = self.setting.as_deref()?;
        pointer.starts_with('/').then_some(pointer)
    }
}

impl Query {
    pub async fn read(&self, consumer: &SubcConsumer) -> Result<Decision, String> {
        let bytes = call_routing(consumer, Op::RoutingWhatIf, self, call_options())
            .await
            .map_err(|error| error.to_string())?;
        self.reply(&bytes)
    }

    /// The decision in a `route.what_if` reply, refused when it answers a
    /// different task or level. Public so a window test can play a recorded
    /// reply through the same checks.
    pub fn reply(&self, bytes: &[u8]) -> Result<Decision, String> {
        let Answer {
            consumer,
            title,
            results: [mut result],
        } = decode(bytes)
            .map_err(|error| format!("a model preview this app cannot read: {error}"))?;
        if consumer != self.consumer || result.iq != f64::from(self.iqs[0]) {
            return Err("a model preview for a different task".into());
        }
        if result.pick.is_some() == result.refusal.is_some() {
            return Err("a model preview must give either a pick or a refusal".into());
        }
        result.title = checked_title(title)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
