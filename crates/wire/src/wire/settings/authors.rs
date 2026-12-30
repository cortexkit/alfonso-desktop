//! A note is about the file, not proof of who changed any one value. A
//! command is weaker still: the file changed while the command ran.
//! Keep these display details out of the plan the person approves.

use super::PlanView;
use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Tool,
    Command,
    /// Only an explicit tool edit identifies who wrote the file.
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Writer {
    /// An incomplete report is not evidence of a direct edit.
    #[serde(default)]
    pub by: By,
    /// A quick session runs without a Fonso. Its missing ID does not
    /// mean that the person edited the file.
    pub agent_id: Option<String>,
    /// Only edits by a worker carry this flag.
    #[serde(default)]
    pub worker: bool,
    /// The command's own description. Never interpret it as a reason.
    pub description: Option<String>,
}

impl Writer {
    fn valid(&self) -> bool {
        self.agent_id
            .as_ref()
            .is_none_or(|id| !id.trim().is_empty())
    }
}

/// Approvals sends the writers on the change itself. The service's local
/// review instead uses indices into one list shared by the entire plan.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Writers {
    /// Omitted if the file changed but no writer could be identified.
    #[serde(default)]
    pub authors: Vec<Writer>,
    /// Only present when the list does not account for all edits.
    #[serde(default)]
    pub others: bool,
}

impl Writers {
    pub(crate) fn from_card(row: &Value) -> Option<Self> {
        let writers = Self::deserialize(row).ok()?;
        if writers.authors.len() > 4
            || (writers.authors.is_empty() && !writers.others)
            || !writers.authors.iter().all(Writer::valid)
        {
            return None;
        }
        Some(writers)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct File {
    /// The service omits the list when no recorded writer is known.
    #[serde(default)]
    authors: Vec<usize>,
    /// Omitted unless a further writer could not be identified.
    #[serde(default)]
    pub others: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Attribution {
    authors: Vec<Writer>,
    /// A service-file-only change need not have any setting rows.
    #[serde(default)]
    field_authors: Vec<File>,
    service_file_authors: Option<File>,
}

impl Attribution {
    pub fn from_plan(plan: &PlanView) -> Option<Self> {
        Self::read(&plan.raw, plan.fields.len())
    }

    /// Indices refer to the unfiltered plan in its original order. A
    /// partial list or an unknown index cannot safely label even one row.
    fn read(value: &Value, fields: usize) -> Option<Self> {
        let notes = Self::deserialize(value).ok()?;
        if notes.authors.is_empty()
            || notes.field_authors.len() != fields
            || !notes.authors.iter().all(Writer::valid)
        {
            return None;
        }
        for file in notes
            .field_authors
            .iter()
            .chain(&notes.service_file_authors)
        {
            if file.authors.iter().any(|&i| i >= notes.authors.len()) {
                return None;
            }
        }
        Some(notes)
    }

    pub fn field(&self, index: usize) -> Option<(&File, impl Iterator<Item = &Writer>)> {
        self.field_authors
            .get(index)
            .map(|row| self.with_writers(row))
    }

    /// `subc.jsonc` has no field index. Its writers must not appear on
    /// the row for `daemon.jsonc`, even when the latter is the only row.
    pub fn service_file(&self) -> Option<(&File, impl Iterator<Item = &Writer>)> {
        self.service_file_authors
            .as_ref()
            .map(|row| self.with_writers(row))
    }

    /// Attribution for the program review identifies the writer but does not
    /// quote a command that might itself contain unrevealed option values.
    pub fn program_writers(&self) -> Option<Writers> {
        let (file, writers) = self.service_file()?;
        let authors = writers
            .cloned()
            .map(|mut writer| {
                writer.description = None;
                writer
            })
            .collect();
        Some(Writers {
            authors,
            others: file.others,
        })
    }

    fn with_writers<'a>(
        &'a self,
        row: &'a File,
    ) -> (&'a File, impl Iterator<Item = &'a Writer> + 'a) {
        (row, row.authors.iter().map(|&i| &self.authors[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::settings::{decode_plan, plan_of};
    use serde_json::json;

    fn recorded(bytes: &[u8]) -> PlanView {
        let reply: Value = serde_json::from_slice(bytes).unwrap();
        let typed =
            plan_of(serde_json::from_value(reply["reply"]["view"].clone()).unwrap()).unwrap();
        let original = decode_plan(&serde_json::to_vec(&reply["reply"]).unwrap()).unwrap();
        assert_eq!(
            Attribution::from_plan(&typed),
            Attribution::from_plan(&original)
        );
        typed
    }

    #[test]
    fn a_worker_and_an_unknown_writer_survive_the_typed_plan_read() {
        let plan = recorded(fixture_bytes!("config-settings-v1/plan-authors.json"));
        let notes = Attribution::from_plan(&plan).unwrap();
        let (file, writers) = notes.field(0).unwrap();
        assert!(!file.others);
        let writers: Vec<_> = writers.collect();
        assert_eq!(writers.len(), 2);
        assert_eq!(writers[0].by, By::Tool);
        assert_eq!(writers[1].by, By::Command);
        assert!(writers[1].worker);
        assert_eq!(writers[1].description.as_deref(), Some("Tidy the settings"));
        assert_eq!(plan.fields[1].project_id.as_deref(), Some("A"));
        let (file, known) = notes.field(1).unwrap();
        assert!(file.others);
        assert_eq!(known.collect::<Vec<_>>(), [writers[0]]);
        let (file, unknown) = notes.field(2).unwrap();
        assert!(file.others && unknown.count() == 0);
        assert!(notes.service_file().is_none());
    }

    #[test]
    fn both_reads_of_a_waiting_change_keep_the_same_command_description() {
        let mut lines = fixture!("config-settings-v1/waiting-change-by-agent.jsonl").lines();
        let status: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        assert_eq!(status["reply"]["status"]["pending_proposals"], 1);
        let plan = recorded(lines.next().unwrap().as_bytes());
        let reread = recorded(lines.next().unwrap().as_bytes());
        assert_eq!(plan.digest, reread.digest);
        assert_eq!(
            Attribution::from_plan(&plan),
            Attribution::from_plan(&reread)
        );
        let notes = Attribution::from_plan(&plan).unwrap();
        let (file, mut writers) = notes.field(0).unwrap();
        assert!(!file.others);
        let writer = writers.next().unwrap();
        assert_eq!(writer.by, By::Command);
        assert_eq!(
            writer.description.as_deref(),
            Some("Show one more result in each report")
        );
        assert!(writers.next().is_none());
    }

    #[test]
    fn the_service_file_is_not_the_daemon_module_setting() {
        let plan = recorded(fixture_bytes!(
            "config-settings-v1/plan-service-file-authors.json"
        ));
        let notes = Attribution::from_plan(&plan).unwrap();
        assert_eq!(notes.field(0).unwrap().1.count(), 0);
        assert_eq!(notes.service_file().unwrap().1.count(), 1);
    }

    #[test]
    fn a_quick_session_is_not_an_unknown_person_and_invalid_indices_name_nobody() {
        let mut raw = json!({"authors":[{"by":"command"}],"field_authors":[{"authors":[0]}]});
        let notes = Attribution::read(&raw, 1).unwrap();
        assert!(notes.field(0).unwrap().1.next().unwrap().agent_id.is_none());
        assert!(Attribution::read(&raw, 2).is_none());
        raw["field_authors"][0]["authors"] = json!([0, 5]);
        assert!(Attribution::read(&raw, 1).is_none());
        assert!(Attribution::read(&json!({}), 0).is_none());
    }
}
