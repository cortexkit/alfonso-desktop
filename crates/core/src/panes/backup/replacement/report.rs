//! Each restore snapshot stands alone. A later one can take back an action,
//! drop a byte count or replace the entire list of unfinished tasks.

use super::account_line;
use crate::module_names::{made_of_id, plain};
use crate::panes::backup::of;
use crate::wire::restore_run::{Action, Part, Run, Snapshot, recovery_cause_words};
use serde_json::{Map, Value};

#[derive(Debug)]
pub struct Report {
    pub heading: String,
    pub computer: String,
    pub notes: Vec<String>,
    pub section: &'static str,
    pub rows: Vec<Row>,
    pub actions: Vec<Action>,
}

#[derive(Debug)]
pub struct Row {
    pub name: String,
    pub status: String,
    pub complete: bool,
}

fn name(id: &str) -> String {
    plain(id)
        .map(str::to_owned)
        .unwrap_or_else(|| made_of_id(id))
}

fn recovery_note(code: &str, group: &str, values: Option<&Map<String, Value>>) -> Option<String> {
    let words = recovery_cause_words(code, group, values)?;
    let says = sentences::text(&words.says);
    Some(
        std::iter::once(says)
            .chain(words.help.as_ref().map(sentences::text))
            .chain(words.command.map(|command| command.into_owned()))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

impl Row {
    fn part(part: &Part) -> Self {
        // A byte count describes the download, not the result of restoring
        // the part. A held part can already have all its bytes.
        let status = match part.state.as_str() {
            "waiting" => "Waiting",
            "held" => "On hold",
            "preparing" => "Preparing",
            "prepared" => "Downloaded",
            "placing" => "Restoring",
            "back" => "Restored",
            "left_out" => "Left out",
            "as_before" => "Unchanged",
            _ => "Status unavailable",
        };
        let status = match (part.state.as_str(), part.done_bytes, part.total_bytes) {
            ("preparing", Some(done), Some(total)) if total > 0 && done <= total => of(done, total),
            _ => status.to_owned(),
        };
        Self {
            name: name(&part.module),
            status,
            complete: matches!(part.state.as_str(), "prepared" | "back"),
        }
    }
}

impl Report {
    pub fn from_snapshot(snapshot: &Snapshot) -> Option<Self> {
        let actions = [
            Action::Stop,
            Action::Undo,
            Action::Dismiss,
            Action::TryAgain,
        ]
        .into_iter()
        .filter(|&action| snapshot.offers(action))
        .collect();
        if let Some(run) = &snapshot.run {
            return Some(Self::current(run, actions));
        }
        let (ended, tasks) = snapshot.finished()?;
        Some(Self {
            heading: format!("{} is back", ended.lost.name),
            computer: ended.lost.name.clone(),
            notes: vec![],
            section: "What’s left to do",
            rows: tasks
                .iter()
                .filter(|task| !task.done)
                .map(|task| Row {
                    name: name(&task.module),
                    status: recovery_note(&task.code, &task.group, Some(&task.values))
                        .unwrap_or_else(|| "Review needed".into()),
                    complete: false,
                })
                .collect(),
            actions,
        })
    }

    fn current(run: &Run, actions: Vec<Action>) -> Self {
        let computer = &run.lost.name;
        let cause = |code: &str| run.causes.iter().any(|cause| cause.code == code);
        let preparing = run
            .step
            .as_ref()
            .is_some_and(|step| step.phase == "prepare");
        let spending = run.state == "stopped" && cause("spending_history_here");
        let heading = match run.state.as_str() {
            "running" if run.reconnecting() && run.undoing => "Undo was interrupted".into(),
            "running" if run.reconnecting() => "The restore was interrupted".into(),
            "running" if run.undoing => "Undoing the restore".into(),
            "running" => format!("Bringing back {computer}"),
            "stopped" if spending => "This computer already has spending records".into(),
            "stopped" if preparing => "The restore stopped during the download".into(),
            "stopped" => "The restore stopped".into(),
            "partial" => "Only part of the backup was restored".into(),
            "expired" => "The restore expired".into(),
            "undone" => "The restore was undone".into(),
            "done" => format!("{computer} is back"),
            _ => "Update Alfonso to see the restore status".into(),
        };
        let mut notes = Vec::new();
        if spending {
            notes.push(
                "Use a computer with no spending history. Alfonso can’t combine the two histories."
                    .into(),
            );
        }
        if (run.lost_removed || matches!(run.state.as_str(), "stopped" | "expired" | "partial"))
            && let Some(line) = account_line(computer, run.changed, run.lost_removed)
        {
            notes.push(line);
        }
        if run.state == "running" && run.alive {
            notes.push("You can close Alfonso while the restore runs.".into());
        } else if run.state == "stopped" && cause("backup_not_ready") {
            notes.push("The backup isn’t ready. Check the connection before trying again.".into());
        } else if run.state == "partial" && cause("update_required") {
            notes.push("Update CortexKit to restore the remaining parts.".into());
        }
        for cause in run.causes.iter().chain(
            run.modules
                .iter()
                .flat_map(|part| part.causes.iter().flatten()),
        ) {
            if let Some(note) = recovery_note(&cause.code, &cause.group, cause.values.as_ref())
                && !notes.contains(&note)
            {
                notes.push(note);
            }
        }
        Self {
            heading,
            computer: computer.clone(),
            notes,
            section: if run.state == "running" && run.alive && !run.undoing && preparing {
                "Downloading the backup"
            } else {
                "Restore progress"
            },
            rows: if spending && !run.changed {
                vec![]
            } else {
                run.modules.iter().map(Row::part).collect()
            },
            actions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_report_shows_the_vaults_five_recovery_key_causes() {
        let id = "0123456789abcdef0123456789abcdef";
        let cases = [
            (
                "recovery_key_earlier",
                "input",
                serde_json::json!({"needs_key_id": {"id": id}}),
                "open only with an earlier recovery key",
                id,
            ),
            (
                "restore_earlier_recovery_key",
                "sign_in",
                serde_json::json!({"needs_key_id": {"id": id}}),
                "weren’t restored",
                id,
            ),
            (
                "recovery_lock_needs_person",
                "settings",
                serde_json::json!({}),
                "doesn’t open the sign-ins and keys",
                "ck auth recovery-key cover",
            ),
            (
                "recovery_lock_mismatch",
                "settings",
                serde_json::json!({}),
                "Nothing changes on this computer",
                "check the computers in your backup",
            ),
            (
                "recovery_lock_wrong_entry",
                "settings",
                serde_json::json!({"own_words": "open"}),
                "Somebody may control one of your computers",
                "Your 24 words still open",
            ),
        ];
        let causes: Vec<_> = cases
            .iter()
            .map(|(code, group, values, _, _)| {
                serde_json::json!({
                    "code": code, "group": group, "values": values, "module": "claustrum",
                })
            })
            .collect();
        let snapshot: Snapshot = serde_json::from_value(serde_json::json!({
            "run": { "run": "test-restore", "state": "partial", "lost": {"name": "Studio", "this_computer": false},
                "changed": true, "lost_removed": false, "alive": false, "modules": [
                    {"module": "claustrum", "state": "left_out", "causes": causes}
                ], "causes": [], "can": [] }, "recent": []
        })).unwrap();
        let report = Report::from_snapshot(&snapshot).unwrap();
        for (_, _, _, say, help) in cases {
            assert!(
                report
                    .notes
                    .iter()
                    .any(|note| note.contains(say) && note.contains(help)),
                "{say}: {:?}",
                report.notes
            );
        }
    }
}
