//! Only use discovery to find the operation. Its own status and watch decide
//! what has happened since, including whether Cancel is still available.

use super::{Error, Op, call};
use crate::wire::{conn::Conn, not_offered};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct OpenArchive {
    pub cut_id: String,
}

#[derive(Debug, Deserialize)]
pub struct Operations {
    archives: Vec<Row>,
}

#[derive(Debug, Deserialize)]
struct Row {
    open: bool,
    kind: String,
    agent_id: String,
    cut_id: String,
    archive_id: Option<String>,
    cancel_requested: bool,
}

pub struct OpenRestore {
    pub agent_id: String,
    pub cut_id: String,
    pub cancel_requested: bool,
}

impl Operations {
    /// There can be several files for a Fonso. Never attach a restore to
    /// another file, or use the most recent finished operation as a guess.
    pub fn restoring(self, file: &str, agent: Option<&str>) -> Result<Option<OpenRestore>, Error> {
        let mut rows = self.archives.into_iter().filter(|row| {
            row.open && row.kind == "restore" && row.archive_id.as_deref() == Some(file)
        });
        let Some(row) = rows.next() else {
            return Ok(None);
        };
        if rows.next().is_some()
            || file.is_empty()
            || row.cut_id.trim().is_empty()
            || row.agent_id.trim().is_empty()
            || agent.is_some_and(|id| id != row.agent_id)
        {
            return Err(Error::UnreadableReply);
        }
        Ok(Some(OpenRestore {
            agent_id: row.agent_id,
            cut_id: row.cut_id,
            cancel_requested: row.cancel_requested,
        }))
    }
}

pub fn operations_params() -> Value {
    json!({})
}

pub async fn operations(conn: &Conn) -> Result<Operations, Error> {
    call(conn, Op::AgentArchives, &operations_params()).await
}

/// A service without discovery still supports starting a restore. A failed
/// read from a service that offers it is not evidence that no restore exists.
pub fn restore_in_progress(
    result: Result<Operations, Error>,
    file: &str,
    agent: Option<&str>,
) -> Result<Option<OpenRestore>, Error> {
    match result {
        Err(Error::Refused(r)) if not_offered(&r.code) => Ok(None),
        other => other?.restoring(file, agent),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::archive::{Targets, body};

    fn admission() -> Value {
        serde_json::from_str(include_str!(
            "../../../../../fixtures/agent-archive-v1.5/admission.json"
        ))
        .unwrap()
    }

    #[test]
    fn a_new_connection_uses_the_archiving_holder_and_restoring_file() {
        let samples = admission();
        let targets: Targets = body(samples[22]["reply"].to_string().as_bytes()).unwrap();
        assert_eq!(
            targets.open_archive.unwrap().cut_id,
            samples[23]["reply"]["result"]["archives"][0]["cut_id"]
        );
        let listing = &samples[44];
        assert_eq!(listing["op"], Op::AgentArchives.name());
        assert_eq!(listing["request"], operations_params());
        let read = || body::<Operations>(listing["reply"].to_string().as_bytes()).unwrap();
        let file = listing["reply"]["result"]["archives"][0]["archive_id"]
            .as_str()
            .unwrap();
        let found = read()
            .restoring(file, Some(&targets.agent_id))
            .unwrap()
            .unwrap();
        assert_eq!(
            found.cut_id,
            samples[43]["reply"]["result"]["open_restore"]["cut_id"]
        );
        assert!(read().restoring("other", None).unwrap().is_none());
        assert!(read().restoring(file, Some("someone else")).is_err());
        let mut value = listing["reply"]["result"].clone();
        value["archives"][1] = value["archives"][0].clone();
        assert!(
            serde_json::from_value::<Operations>(value.clone())
                .unwrap()
                .restoring(file, None)
                .is_err()
        );
        for i in [0, 1] {
            value["archives"][i]["open"] = false.into();
        }
        assert!(
            serde_json::from_value::<Operations>(value)
                .unwrap()
                .restoring(file, None)
                .unwrap()
                .is_none()
        );
    }
}
