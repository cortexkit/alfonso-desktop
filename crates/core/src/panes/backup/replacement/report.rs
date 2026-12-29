//! Each restore snapshot stands alone. A later one can take back an action,
//! drop a byte count or replace the entire list of unfinished tasks.

use super::account_line;
use crate::module_names::{made_of_id, plain};
use crate::panes::backup::of;
use crate::wire::restore_run::{Action, Part, Run, Snapshot};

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
                    status: "Review needed".into(),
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
