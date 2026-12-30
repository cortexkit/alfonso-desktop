//! A change someone made in a module's settings file outside this app, as
//! Subconscious reports it on a computer where settings changes need
//! approval: the plan it filed an approval card for (`config.status`), the
//! files that plan's view groups it by (`config.plan_get`), and the files
//! Undo the changes left as they were (`config.revert`). Each reply is read as
//! the bodies Subconscious's pinned samples hold, so one decoder reads a
//! sample and a live reply alike.

use serde::Deserialize;
use serde_json::Value;
use subc_control::config::{ConfigControlResponse, ConfigStatus};

use super::{PlanView, member, optional, reencoded};

mod capture;
pub use capture::{SkippedFile, capture_files, skipped_files};
pub mod programs;

/// A reason this app recognises for a settings change waiting without a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoCardCode {
    NoApprovingDevice,
    OnlyThisComputer,
    TooManyChanges,
}

impl NoCardCode {
    pub(super) fn from_status(
        status: &Value,
        has_card: bool,
    ) -> Result<Option<Self>, serde_json::Error> {
        let code = optional::<String>(status, "pending_settings_card_code")?;
        Ok(match (has_card, code.as_deref()) {
            (false, Some("no_approving_device")) => Some(Self::NoApprovingDevice),
            (false, Some("only_this_computer")) => Some(Self::OnlyThisComputer),
            (false, Some("too_many_changes")) => Some(Self::TooManyChanges),
            _ => None,
        })
    }
}

/// What `config.status` says about a change waiting in the settings files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusCard {
    /// The digest of the plan Subconscious filed an approval card for,
    /// while that change waits.
    pub card: Option<String>,
    /// Why Subconscious filed no card for the change that waits, in its own
    /// words, such as a change too big for the phone's card.
    pub no_card: Option<String>,
    /// Why no card was filed, if the service gives a code this app knows.
    pub no_card_code: Option<NoCardCode>,
    pub waiting_project_files: Vec<WaitingProjectFile>,
}

impl StatusCard {
    /// There can be a waiting plan even if status has no proposal count.
    pub fn reports_no_card(&self) -> bool {
        self.card.is_none()
            && (self.no_card_code.is_some()
                || self
                    .no_card
                    .as_ref()
                    .is_some_and(|why| !why.trim().is_empty()))
    }
}

/// A repeat read of the same status does not need another capture if neither
/// a card nor a module row can name the change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureStatus {
    pub base_revision: u64,
    pub revision: u64,
    pub proposals: u64,
    pub programs: Vec<(String, String)>,
}

pub fn capture_status_of(status: &ConfigStatus) -> CaptureStatus {
    let mut programs: Vec<_> = status
        .waiting_programs
        .iter()
        .map(|program| (program.module_id.clone(), program.reason.code.clone()))
        .collect();
    programs.sort();
    CaptureStatus {
        base_revision: status.base_revision,
        revision: status.revision,
        proposals: status.pending_proposals,
        programs,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct WaitingProjectFile {
    pub module_id: String,
    pub project_id: String,
    pub path: String,
}

/// `config.status` as the typed call reads it.
pub fn status_of(status: ConfigStatus) -> Result<StatusCard, serde_json::Error> {
    decode_status(&reencoded(&ConfigControlResponse::Status { status }))
}

/// A `config.status` reply body: `{"op": "config.status", "status": {...}}`.
pub fn decode_status(body: &[u8]) -> Result<StatusCard, serde_json::Error> {
    let reply: Value = serde_json::from_slice(body)?;
    let status: Value = member(&reply, "status")?;
    let card: Option<String> = optional(&status, "pending_settings_card")?;
    Ok(StatusCard {
        no_card_code: NoCardCode::from_status(&status, card.is_some())?,
        card,
        no_card: optional(&status, "pending_settings_card_reason")?,
        waiting_project_files: optional(&status, "waiting_project_files")?.unwrap_or_default(),
    })
}

/// One settings file a waiting change was made in, as the plan's view groups
/// the change for showing it. Only for showing: what an approval covers is
/// the plan its digest names, never this grouping.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ChangedFile {
    pub module_id: String,
    /// Whose file it is: `user`, `workspace` or `project`.
    pub layer: String,
    pub path: String,
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    /// The projects that take a workspace file's settings.
    #[serde(default)]
    pub affected_projects: Vec<String>,
}

/// The files a plan's view says someone changed. None for a plan that is not
/// about a change made in the files, such as one this app's Settings made.
pub fn changed_files(plan: &PlanView) -> Result<Option<Vec<ChangedFile>>, serde_json::Error> {
    match plan.raw.get("settings_file_change") {
        None | Some(Value::Null) => Ok(None),
        Some(change) => member(change, "files").map(Some),
    }
}

/// A changed setting whose new value loosens a protection.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Loosened {
    pub module_id: String,
    pub path: String,
    /// Absent, or null, for the person's own settings.
    #[serde(default)]
    pub project_id: Option<String>,
}

/// The settings of `plan` that Subconscious says loosen a protection
/// (`field_directions`). One it can't classify, or says nothing of, is not
/// among them, and neither is a row this app can't read.
pub fn loosened(plan: &PlanView) -> Vec<Loosened> {
    plan.raw
        .get("field_directions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| row.get("direction").and_then(Value::as_str) == Some("loosens"))
        .filter_map(|row| Loosened::deserialize(row).ok())
        .collect()
}

/// A file Undo the changes left as it was, with Subconscious's reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedFile {
    pub path: String,
    pub code: Option<String>,
    /// Subconscious's own words for why the file was left.
    pub message: String,
}

#[derive(Deserialize)]
struct FileRow {
    path: String,
    status: String,
    code: Option<String>,
    message: Option<String>,
}

/// The files a `config.revert` reply's `files` list, or its refusal's
/// `detail.files`, says were refused. A row this app can't read is left
/// out rather than failing the others.
pub fn refused_files(files: Option<&Value>) -> Vec<RefusedFile> {
    let Some(Value::Array(rows)) = files else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| serde_json::from_value::<FileRow>(row.clone()).ok())
        .filter(|row| row.status == "refused")
        .map(|row| RefusedFile {
            message: row
                .message
                .clone()
                .or_else(|| row.code.clone())
                .unwrap_or_default(),
            path: row.path,
            code: row.code,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::settings::decode_plan;

    fn sample(name: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/config-settings-v1")
            .join(name);
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn status_names_the_card_its_plan_view_carries() {
        let exchange = sample("settings-card-open.json");
        let status = decode_status(exchange["reply"].to_string().as_bytes()).unwrap();
        let view = json_view(&exchange["plan_get_view"]);
        assert_eq!(status.card.as_deref(), Some(view.digest.as_str()));
        assert_eq!(status.no_card, None);
        let files = changed_files(&view).unwrap().unwrap();
        assert_eq!(
            files,
            [ChangedFile {
                module_id: "demo".into(),
                layer: "user".into(),
                path: "/home/example/cortexkit/demo.jsonc".into(),
                workspace_id: None,
                project_id: None,
                affected_projects: Vec::new(),
            }]
        );
    }

    #[test]
    fn the_typed_status_reads_as_the_sample_body() {
        let exchange = sample("settings-card-open.json");
        let typed: ConfigStatus =
            serde_json::from_value(exchange["reply"]["status"].clone()).unwrap();
        assert_eq!(
            status_of(typed).unwrap(),
            decode_status(exchange["reply"].to_string().as_bytes()).unwrap()
        );
    }

    #[test]
    fn project_status_replies_do_not_name_a_settings_card() {
        for name in [
            "project-status-file-errors.json",
            "project-status-root-io.json",
            "project-status-workspace-file-error.json",
        ] {
            let reply = sample(name)["reply"].take();
            let ConfigControlResponse::Status { status } = serde_json::from_value(reply).unwrap()
            else {
                panic!("not a status reply: {name}");
            };
            assert_eq!(status_of(status).unwrap(), StatusCard::default(), "{name}");
        }
    }

    #[test]
    fn a_status_without_a_card_says_why() {
        let body = br#"{"op":"config.status","status":{"pending_settings_card_reason":"too many changes for the phone card"}}"#;
        let status = decode_status(body).unwrap();
        assert_eq!(status.card, None);
        assert_eq!(
            status.no_card.as_deref(),
            Some("too many changes for the phone card")
        );
    }

    #[test]
    fn config_plan_fallback_has_the_live_waiting_program_and_revision() {
        let mut reply = sample("settings-card-open.json")["reply"].clone();
        let status = &mut reply["status"];
        status
            .as_object_mut()
            .unwrap()
            .remove("pending_settings_card");
        status["revision"] = 4.into();
        status["base_revision"] = 1.into();
        status["pending_proposals"] = 1.into();
        status["waiting_programs"] = serde_json::json!([
            {"module_id":"example","code":"needs_approval","message":"A program was replaced"}
        ]);
        let ConfigControlResponse::Status { status } = serde_json::from_value(reply).unwrap()
        else {
            panic!("expected a bare config.status reply");
        };
        assert_eq!(
            capture_status_of(&status),
            CaptureStatus {
                base_revision: 1,
                revision: 4,
                proposals: 1,
                programs: vec![("example".into(), "needs_approval".into())],
            }
        );
    }

    #[test]
    fn only_the_settings_said_to_loosen_a_protection_are_named() {
        let mut view = sample("plan-edit-field-directions.json")["reply"]["view"].clone();
        let row = |module: Value, direction: &str| serde_json::json!({"module_id": module, "path": "/more", "direction": direction});
        let rows = view["field_directions"].as_array_mut().unwrap();
        rows.extend([row("demo".into(), "later"), row(7.into(), "loosens")]);
        assert_eq!(
            loosened(&json_view(&view)),
            [Loosened {
                module_id: "demo".into(),
                path: "/rising".into(),
                project_id: None
            }]
        );
    }

    #[test]
    fn a_plan_made_in_this_app_is_no_file_change() {
        let exchange = sample("plan-edit.json");
        let view = json_view(&exchange["reply"]["view"]);
        assert_eq!(changed_files(&view).unwrap(), None);
    }

    #[test]
    fn a_workspace_file_names_the_projects_that_take_it() {
        let projection = sample("workspace-settings-card.json");
        let mut view = sample("settings-card-open.json")["plan_get_view"].clone();
        view["settings_file_change"] =
            projection["view_projection"]["settings_file_change"].clone();
        let files = changed_files(&json_view(&view)).unwrap().unwrap();
        assert_eq!(files[0].layer, "workspace");
        assert_eq!(files[0].workspace_id.as_deref(), Some("W"));
        assert_eq!(files[0].affected_projects, ["first", "second"]);
    }

    #[test]
    fn undo_refusals_keep_each_files_own_reason() {
        let changed = sample("revert-changed.json");
        assert_eq!(
            refused_files(changed["reply"]["detail"].get("files")),
            [RefusedFile {
                path: "/home/example/cortexkit/demo.jsonc".into(),
                code: Some("config_changed_since_review".into()),
                message: "the user file changed since planning".into(),
            }]
        );
        let unknown = sample("revert-unknown.json");
        assert!(refused_files(unknown["reply"]["detail"].get("files")).is_empty());
        let restored = sample("revert-success.json");
        assert!(refused_files(restored["reply"].get("files")).is_empty());
    }

    #[test]
    fn project_file_status_recordings_name_the_waiting_file_but_no_card() {
        for recording in [
            include_bytes!(
                "../../../../../fixtures/config-project-files-v1-pretag/status-stamped.json"
            )
            .as_slice(),
            include_bytes!(
                "../../../../../fixtures/config-project-files-v1-pretag/status-hand-edited.json"
            )
            .as_slice(),
        ] {
            let exchange: Value = serde_json::from_slice(recording).unwrap();
            let status = decode_status(exchange["reply"].to_string().as_bytes()).unwrap();
            let typed: ConfigStatus =
                serde_json::from_value(exchange["reply"]["status"].clone()).unwrap();
            assert_eq!(status_of(typed).unwrap(), status);
            assert_eq!(status.card, None);
            assert_eq!(
                status.waiting_project_files,
                [WaitingProjectFile {
                    module_id: "a".into(),
                    project_id: "project-one".into(),
                    path: "/home/example/repos/project/.cortexkit/a.jsonc".into(),
                }]
            );
        }
    }

    #[test]
    fn project_file_capture_recordings_keep_the_files_through_the_typed_reply() {
        let decode = |recording: &[u8]| {
            let exchange: Value = serde_json::from_slice(recording).unwrap();
            assert_eq!(exchange["request"], serde_json::json!({"op":"config.plan"}));
            let ConfigControlResponse::Plan { view } =
                serde_json::from_value(exchange["reply"].clone()).unwrap()
            else {
                panic!("expected a bare config.plan reply")
            };
            super::super::plan_of(view).unwrap()
        };
        let plan = decode(include_bytes!(
            "../../../../../fixtures/config-project-files-v1-pretag/project-plan-capture.json"
        ));
        let files = capture_files(&plan).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].project_id.as_deref(), Some("A"));
        assert_eq!(files[1].workspace_id.as_deref(), Some("W"));
        let skipped = skipped_files(&plan);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].project_id.as_deref(), Some("B"));
        assert_eq!(skipped[0].code, "config_unavailable");

        let plan = decode(include_bytes!(
            "../../../../../fixtures/config-project-files-v1-pretag/pending-proposal.json"
        ));
        let files = capture_files(&plan).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].path, "/home/example/cortexkit/a.jsonc");
        assert_eq!(
            files[1].path,
            "/home/example/repos/project/.cortexkit/a.jsonc"
        );
        assert_eq!(files[1].project_id.as_deref(), Some("project-one"));
        assert_eq!(plan.fields.len(), 2);
    }

    fn json_view(view: &Value) -> PlanView {
        decode_plan(
            serde_json::json!({"op": "config.plan_get", "view": view})
                .to_string()
                .as_bytes(),
        )
        .unwrap()
    }
}
