//! The preview object and submission stream are separate invocations.

use serde::Deserialize;
use serde_json::{Map, Value};

use super::fix::Confirmation;
use super::{Event, Line, Run, objects};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct KeptLocal {
    pub owner: String,
    pub sentence: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct IssueTarget {
    pub owner: String,
    pub repository: String,
    pub public: bool,
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssuePreview {
    pub digest: String,
    pub targets: Vec<IssueTarget>,
    pub kept_local: Vec<KeptLocal>,
}

pub fn decode_issue_preview(json: &[u8]) -> serde_json::Result<IssuePreview> {
    #[derive(Deserialize)]
    struct PreviewObject {
        schema: PreviewSchema,
        digest: String,
        #[serde(deserialize_with = "objects")]
        targets: Vec<IssueTarget>,
        #[serde(deserialize_with = "objects")]
        kept_local: Vec<KeptLocal>,
    }

    #[derive(Deserialize)]
    enum PreviewSchema {
        #[serde(rename = "ck.doctor.issue_preview/v1")]
        V1,
    }

    let fields: Map<String, Value> = serde_json::from_slice(json)?;
    let PreviewObject {
        schema: PreviewSchema::V1,
        digest,
        targets,
        kept_local,
    } = serde_json::from_value(Value::Object(fields))?;
    Ok(IssuePreview {
        digest,
        targets,
        kept_local,
    })
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct FiledIssue {
    pub owner: String,
    pub url: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct FailedIssue {
    pub owner: String,
    pub sentence: String,
}

words!(FilingOutcome { Filed = "filed", PartlyFiled = "partly_filed", NoneFiled = "none_filed" });

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct IssueResult {
    #[serde(deserialize_with = "objects")]
    pub filed: Vec<FiledIssue>,
    #[serde(deserialize_with = "objects")]
    pub failed: Vec<FailedIssue>,
    #[serde(deserialize_with = "objects")]
    pub kept_local: Vec<KeptLocal>,
    pub outcome: FilingOutcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueOutcome {
    AllFiled,
    FilingFailed,
    NotConfirmed,
    ReportChanged,
    Refused,
    OtherExit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IssueState {
    pub run: Run<IssueOutcome>,
    pub preview: Option<IssuePreview>,
    pub confirmation: Confirmation,
    pub result: Option<IssueResult>,
}

impl IssueState {
    pub fn new(preview: IssuePreview) -> Self {
        Self {
            preview: Some(preview),
            ..Self::default()
        }
    }

    pub fn apply(&mut self, line: Line) {
        match self.run.observe(line) {
            Some(Event::IssueConfirmation(event)) => self.confirmation.apply(event),
            Some(Event::IssueResult(result)) => self.result = Some(result),
            Some(Event::End(end)) => {
                let outcome = match end.exit_code {
                    0 => IssueOutcome::AllFiled,
                    1 => IssueOutcome::FilingFailed,
                    2 if self
                        .run
                        .last_error
                        .as_ref()
                        .and_then(|err| err.code.as_deref())
                        == Some("report_changed") =>
                    {
                        IssueOutcome::ReportChanged
                    }
                    2 if self.confirmation.did_not_approve() => IssueOutcome::NotConfirmed,
                    2 => IssueOutcome::Refused,
                    _ => IssueOutcome::OtherExit,
                };
                self.run.end(end.exit_code, outcome);
            }
            _ => {}
        }
    }

    pub fn process_ended(&mut self, exit_code: Option<i32>) {
        self.run.process_ended(exit_code);
    }
}
