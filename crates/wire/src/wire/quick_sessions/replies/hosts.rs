//! Agent Coordination decides which programs a computer can start. A runner
//! can load models on demand, so an empty model list cannot decide this.

use super::{Deserialize, Error, Value, deserialize_present, from_object, required, result_object};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum HostState {
    Ready,
    NotInstalled,
    SwitchedOff,
    Broken,
    NotAllowed,
    NoModels,
    NotAnswering,
    /// A reason added by a newer service never makes a program startable.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Host {
    pub runner: String,
    pub harness: String,
    pub title: String,
    pub hire: bool,
    pub quick_session: bool,
    /// Absent when a runner didn't answer. That tells us nothing about
    /// whether a particular chat could switch programs.
    #[serde(default, deserialize_with = "deserialize_present")]
    pub can_leave: Option<bool>,
    pub state: HostState,
}

impl Host {
    pub fn can_hire(&self) -> bool {
        self.hire && self.state == HostState::Ready
    }

    pub fn can_open(&self) -> bool {
        self.quick_session && self.state == HostState::Ready
    }
}

/// Preserve the service's order. Two rows with the same start parameters
/// cannot be distinguished on submission, even if they have different titles.
pub fn decode_hosts(body: &[u8]) -> Result<Vec<Host>, Error> {
    let rows: Vec<Value> = required(&mut result_object(body)?, "hosts")?;
    let mut hosts = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        match from_object::<Host>(row) {
            Ok(host)
                if [&host.runner, &host.harness, &host.title]
                    .iter()
                    .all(|s| !s.trim().is_empty()) =>
            {
                hosts.push(host)
            }
            _ => crate::log_line!("chat.hosts: unreadable program at index {index}"),
        }
    }
    let mut keys = std::collections::BTreeSet::new();
    for host in &hosts {
        if !keys.insert((&host.runner, &host.harness)) {
            return Err(serde::de::Error::custom("duplicate chat program"));
        }
    }
    Ok(hosts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::quick_sessions::hosts;
    use serde_json::json;

    fn read(value: Value) -> Vec<Host> {
        decode_hosts(&serde_json::to_vec(&json!({"result":value})).unwrap()).unwrap()
    }

    fn ready() -> Value {
        serde_json::from_str(fixture!("chat-hosts-v1-pretag/all-ready.json")).unwrap()
    }

    #[test]
    fn the_programs_for_each_form_stay_in_served_order() {
        let request = hosts();
        assert_eq!(request.op().name(), "chat.hosts");
        assert_eq!(request.op().module(), "prefrontal");
        assert_eq!(request.params(), &json!({}));
        let list = read(ready());
        assert_eq!(
            list.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(),
            ["Model Runner", "OpenCode 2", "Claude Code", "Pi"]
        );
        assert!(list.iter().all(Host::can_open));
        assert_eq!(
            list.iter()
                .filter(|h| h.can_hire())
                .map(|h| h.harness.as_str())
                .collect::<Vec<_>>(),
            ["broca", "opencode2", "claude-code"]
        );
        assert_eq!(list[3].runner, "thalamus-harness");
        assert!(
            read(serde_json::from_str(fixture!("chat-hosts-v1-pretag/new-computer.json")).unwrap())
                .is_empty()
        );
        assert!(decode_hosts(br#"{"result":{}}"#).is_err());
    }

    #[test]
    fn only_a_ready_program_can_start_either_kind_of_chat() {
        use HostState::*;
        let pages: Vec<Value> =
            serde_json::from_str(fixture!("chat-hosts-v1-pretag/one-of-each-state.json")).unwrap();
        let lists: Vec<_> = pages.into_iter().map(read).collect();
        assert_eq!(lists.len(), 5);
        assert_eq!(lists[3][2].state, NoModels);
        assert_eq!(lists[0][1].state, SwitchedOff);
        assert_eq!(
            lists.iter().map(|list| list[3].state).collect::<Vec<_>>(),
            [NotInstalled, Broken, NotAllowed, Ready, NotAnswering]
        );
        for host in lists.iter().flatten().filter(|host| host.state != Ready) {
            assert!(!host.can_open() && !host.can_hire());
        }
        let partial = read(
            serde_json::from_str(fixture!("chat-hosts-v1-pretag/runner-not-answering.json"))
                .unwrap(),
        );
        assert_eq!(partial[0].can_leave, None);
        assert_eq!(partial[1].can_leave, Some(true));
        assert!(partial[2].can_hire() && partial[2].can_open());
    }

    #[test]
    fn a_bad_row_does_not_hide_a_neighbor_or_enable_a_new_reason() {
        let mut page = ready();
        page["hosts"][0]["state"] = json!("being_repaired");
        page["hosts"][1]["hire"] = Value::Null;
        page["hosts"][2]["quick_session"] = json!(false);
        page["hosts"][2]["can_leave"] = json!(false);
        let list = read(page);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].state, HostState::Unknown);
        assert!(!list[0].can_open() && !list[0].can_hire());
        assert!(list[1].can_hire() && !list[1].can_open());
        assert_eq!(list[1].can_leave, Some(false));
        assert!(list[2].can_open());
    }
}
