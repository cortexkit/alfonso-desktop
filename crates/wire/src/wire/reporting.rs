use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;

/// A head in Prefrontal's workspace reporting tree.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ReportLink {
    pub agent_id: String,
    pub name: String,
}

/// Reporting links as one reply supplies them (a fleet row or
/// `agent.details`), kept apart from a project hire's `supervisorAgentId`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ReportingLinks {
    /// The workspace head this Alfonso reports to. Older replies and Alfonsos
    /// without a workspace head above them omit the link.
    #[serde(default, deserialize_with = "read_supervisor")]
    pub reports_to: Option<ReportLink>,
    /// The heads that report directly to this Alfonso, in Prefrontal's order.
    /// Older replies, fleet rows, and details for non-heads can omit the list;
    /// an empty list says Prefrontal checked and found none.
    #[serde(default, deserialize_with = "read_reports")]
    pub reports: Option<Vec<ReportLink>>,
}

fn read_supervisor<'de, D: Deserializer<'de>>(d: D) -> Result<Option<ReportLink>, D::Error> {
    read(d, "reports_to")
}

fn read_reports<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<ReportLink>>, D::Error> {
    read(d, "reports")
}

/// Unreadable reporting links must not cost the rest of the Alfonso's row
/// or turn an unreadable list into a known empty one.
fn read<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    d: D,
    field: &str,
) -> Result<Option<T>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(value.and_then(|value| match serde_json::from_value(value) {
        Ok(links) => Some(links),
        Err(error) => {
            log_line!("reporting links: skipped {field}: {error}");
            None
        }
    }))
}

/// Prefrontal's answer to a change of whom a head reports to: the workspace
/// head it reports to now, or none when it reports to the person. The rest
/// of the reply, Entorhinal's record of the change, isn't shown.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct SupervisorSet {
    /// Prefrontal always sends the member; null puts the head under the
    /// person.
    pub supervisor_agent_id: Option<String>,
}

/// `agent.set_supervisor`: puts the head `agent` under the workspace head
/// `supervisor`, or with none back under the person. Prefrontal asks for
/// the computer's check before it passes the change to Entorhinal. `key`
/// names the change: the same key again answers with the first reply.
pub fn set_supervisor(
    agent: &str,
    supervisor: Option<&str>,
    key: &str,
) -> super::agent_details::Request {
    super::agent_details::Request::new(
        super::Op::CoreAgentSetSupervisor,
        agent,
        serde_json::json!({
            "agent_id": agent,
            "request_key": key,
            "supervisor_agent_id": supervisor,
        }),
    )
}

/// Prefrontal's reply to [`set_supervisor`]: the change made, or its
/// refusal's code. Refusals, the person's answer to the computer's check
/// among them, come as module errors.
pub fn set_supervisor_reply(
    result: Result<Vec<u8>, subc_client_rs::CallError>,
) -> Result<SupervisorSet, super::agent_details::Failure> {
    super::agent_details::reply(super::Op::CoreAgentSetSupervisor, result)
}

#[cfg(test)]
mod tests;
