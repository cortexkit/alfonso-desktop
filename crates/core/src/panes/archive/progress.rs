use crate::wire::archive::{Cancelled, Kind, Refusal, Stage, Status, Turn};

use super::{Facts, refusal_words};

pub const STOP_TURN: &str = "Stop its turn";

pub fn restoring_title(name: &str) -> String {
    format!("Bringing {name} back")
}

/// A watched archive or restore can outlive the dialog. Reads and watch frames
/// update the same state, so a late reply cannot make a finished operation cancellable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub kind: Kind,
    pub cut_id: String,
    pub agent_id: String,
    stage: Option<Stage>,
    import_modules: Vec<String>,
    cancel_too_late: bool,
    kept_chat_copy: bool,
}

impl Progress {
    pub fn new(kind: Kind, cut_id: String, agent_id: String) -> Self {
        Self {
            kind,
            cut_id,
            agent_id,
            stage: None,
            import_modules: Vec::new(),
            cancel_too_late: false,
            kept_chat_copy: false,
        }
    }

    pub fn apply_status(&mut self, status: Status) -> bool {
        if status.cut_id != self.cut_id || status.agent_id != self.agent_id {
            return false;
        }
        let kept = self.kind == Kind::Archive
            && matches!(status.state, Stage::Done)
            && status.kept_chat_copy;
        let changed = self.apply(status.state);
        let newly_kept = kept && matches!(self.stage(), Some(Stage::Done)) && !self.kept_chat_copy;
        self.kept_chat_copy |= newly_kept;
        changed || newly_kept
    }

    pub fn apply_cancel(&mut self, reply: Cancelled) -> bool {
        reply.cut_id == self.cut_id && self.apply(reply.state)
    }

    /// The caller can read status after this refusal without sending Cancel again.
    pub fn apply_cancel_refusal(&mut self, refusal: &Refusal) -> bool {
        if refusal.code != "cancel_too_late" || self.cancel_too_late {
            return false;
        }
        self.cancel_too_late = true;
        true
    }

    fn apply(&mut self, next: Stage) -> bool {
        let Some(next_rank) = rank(self.kind, &next) else {
            return false;
        };
        if let Some(current) = &self.stage
            && (terminal(current)
                || rank(self.kind, current).is_some_and(|rank| next_rank < rank)
                || *current == next)
        {
            return false;
        }
        if let Stage::Failed { code, .. } = &next {
            log_line!("archive: operation ended ({code})");
        }
        if let Stage::Importing { module } = &next {
            if self.import_modules.contains(module) {
                return false;
            }
            self.import_modules.push(module.clone());
        }
        self.stage = Some(next);
        true
    }

    /// One row per observed module. A coalesced watch may skip this step or
    /// skip some modules; no rows are made up for work that was not reported.
    pub fn imports<'a>(&'a self, facts: &'a Facts<'_>) -> impl Iterator<Item = ImportLine<'a>> {
        self.import_modules.iter().map(|module| ImportLine {
            module,
            line: unpacking(module, facts),
            active: matches!(self.stage(), Some(Stage::Importing { module: current }) if current == module),
        })
    }

    pub fn stage(&self) -> Option<&Stage> {
        self.stage.as_ref()
    }

    pub fn offers_cancel(&self) -> bool {
        !self.cancel_too_late
            && !matches!(
                self.stage(),
                Some(
                    Stage::MovingLocation
                        | Stage::Claiming
                        | Stage::Activating { .. }
                        | Stage::Releasing { .. }
                        | Stage::Cancelling
                        | Stage::Done
                        | Stage::Failed { .. }
                )
            )
    }

    pub fn stop_turn(&self) -> Option<&Turn> {
        match self.stage() {
            Some(Stage::WaitingForTurn(turn)) if self.offers_cancel() => Some(turn),
            _ => None,
        }
    }

    pub fn phase(&self) -> Phase<'_> {
        match self.stage() {
            Some(Stage::Cancelling) => Phase::Cancelling,
            Some(Stage::Done) => Phase::Done,
            Some(Stage::Failed { code, .. }) if code == "cancelled" => Phase::Cancelled,
            Some(Stage::Failed { step, code, .. }) => Phase::Failed { step, code },
            _ => Phase::Working,
        }
    }

    /// Retrying immediately with the same programs cannot change the format
    /// the writer declares. The person can start a new archive after updating CortexKit.
    pub fn offers_new_archive(&self) -> bool {
        self.kind == Kind::Archive
            && match self.phase() {
                Phase::Cancelled => true,
                Phase::Failed { code, .. } => code != "archive_format_unconfirmed",
                _ => false,
            }
    }

    pub fn words(&self, facts: &Facts<'_>) -> ProgressWords {
        let name = facts.name;
        let computer = facts.computer;
        let kind = self.kind;
        let not_finished = || match kind {
            Kind::Archive => format!("{name} wasn’t archived"),
            Kind::Restore => format!("{name} wasn’t brought back"),
        };
        let mut words = ProgressWords {
            title: match kind {
                Kind::Archive => format!("Archiving {name}"),
                Kind::Restore => restoring_title(name),
            },
            line: None,
            note: None,
            kept_copy: None,
            close_note: Some(match kind {
                Kind::Archive => "You can close this. The archive goes on.",
                Kind::Restore => "You can close this. Bringing it back goes on.",
            }),
        };
        let Some(stage) = self.stage() else {
            if kind == Kind::Restore {
                words.line = Some("Checking restore progress…".into());
            }
            return words;
        };
        match stage {
            Stage::WaitingForTurn(_) => {
                words.line = Some("Finishing its current turn".into());
                words.note = Some(format!(
                    "{name} is answering. The archive starts when that turn ends."
                ));
            }
            Stage::Releasing { waiting_on } => {
                words.line = stage_line("releasing", None, facts);
                if !waiting_on.is_empty() {
                    let waiting = waiting_on
                        .iter()
                        .map(|module| facts.module(module))
                        .collect::<Vec<_>>()
                        .join(", ");
                    words.note = Some(format!("Waiting for {waiting}."));
                }
            }
            Stage::Done => {
                if self.kept_chat_copy && kind == Kind::Archive {
                    words.kept_copy = Some(format!(
                        "{computer} kept its own copy of the chats, because it had changed."
                    ));
                }
                words.close_note = None;
                (words.title, words.note) = match kind {
                    Kind::Archive => (
                        format!("{name} is archived"),
                        Some(format!(
                            "The file is on {computer} only. It is not in your nightly backup."
                        )),
                    ),
                    Kind::Restore => (
                        format!("{name} is back"),
                        Some(format!("{name} now runs on {computer}.")),
                    ),
                };
            }
            Stage::Failed { step, code, detail } => {
                words.close_note = None;
                words.title = not_finished();
                let cancelled = code == "cancelled";
                words.note = Some(match (kind, cancelled) {
                    (Kind::Archive, false) => {
                        format!("{name} is where it was and runs again. No file was kept.")
                    }
                    (Kind::Restore, false) => {
                        format!("{name} is still archived. The file is unchanged.")
                    }
                    (Kind::Archive, true) => {
                        format!("You cancelled it. {name} is where it was and runs again.")
                    }
                    (Kind::Restore, true) => format!("You cancelled it. {name} is still archived."),
                });
                // This operation did not move the Alfonso, but another
                // computer changed its location while the operation ran.
                if matches!(code.as_str(), "restore_lost" | "location_moved") {
                    words.note = None;
                }
                if !cancelled {
                    let reason = refusal_words(
                        &Refusal {
                            code: code.clone(),
                            detail: detail.clone(),
                        },
                        facts,
                    );
                    let module = detail.as_ref().and_then(|d| d.get("module")?.as_str());
                    words.line = Some(
                        stage_line(step, module, facts)
                            .map_or_else(|| reason.clone(), |line| format!("{line}: {reason}")),
                    );
                }
            }
            Stage::Saving { module } => words.line = stage_line("saving", Some(module), facts),
            Stage::Importing { module } => {
                words.line = stage_line("importing", Some(module), facts)
            }
            Stage::Freezing => words.line = stage_line("freezing", None, facts),
            Stage::Sealing => words.line = stage_line("sealing", None, facts),
            Stage::Writing => words.line = stage_line("writing", None, facts),
            Stage::Written => words.line = stage_line("written", None, facts),
            Stage::MovingLocation => words.line = stage_line("moving_location", None, facts),
            Stage::TakingOver => words.line = stage_line("taking_over", None, facts),
            Stage::Checking { .. } => words.line = stage_line("checking", None, facts),
            Stage::Claiming => words.line = stage_line("claiming", None, facts),
            Stage::Activating { .. } => words.line = stage_line("activating", None, facts),
            Stage::Cancelling => words.line = stage_line("cancelling", None, facts),
        }
        words
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Phase<'a> {
    Working,
    Cancelling,
    Done,
    Cancelled,
    Failed { step: &'a str, code: &'a str },
}

#[derive(Debug, PartialEq, Eq)]
pub struct ProgressWords {
    pub title: String,
    pub line: Option<String>,
    pub note: Option<String>,
    pub kept_copy: Option<String>,
    pub close_note: Option<&'static str>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ImportLine<'a> {
    pub module: &'a str,
    pub line: String,
    pub active: bool,
}

fn unpacking(module: &str, facts: &Facts<'_>) -> String {
    match facts.part(module) {
        Some(part) => format!("Unpacking its {part}"),
        None => "Unpacking the file".into(),
    }
}

fn terminal(stage: &Stage) -> bool {
    matches!(stage, Stage::Done | Stage::Failed { .. })
}

fn rank(kind: Kind, stage: &Stage) -> Option<u8> {
    use Kind::{Archive, Restore};
    use Stage::*;
    Some(match (kind, stage) {
        (Archive, WaitingForTurn(_)) | (Restore, TakingOver) => 0,
        (Archive, Freezing) | (Restore, Checking { .. }) => 1,
        (Archive, Saving { .. }) | (Restore, Importing { .. }) => 2,
        (Archive, Sealing) | (Restore, Claiming) => 3,
        (Archive, Writing) | (Restore, Activating { .. }) => 4,
        (Archive, Written) => 5,
        (Archive, MovingLocation) => 6,
        (_, Releasing { .. }) => 7,
        (_, Cancelling) => 8,
        (_, Done | Failed { .. }) => 9,
        _ => return None,
    })
}

pub fn stage_line(step: &str, module: Option<&str>, facts: &Facts<'_>) -> Option<String> {
    let name = facts.name;
    let computer = facts.computer;
    Some(match step {
        "waiting_for_turn" => "Finishing its current turn".into(),
        "freezing" => format!("Stopping {name}"),
        "saving" => match module {
            Some("prefrontal" | "prefrontal-core") => "Saving its board and asks",
            Some("magic-context") => "Saving its summaries and notes",
            _ => "Saving its conversation",
        }
        .into(),
        "sealing" => "Sealing the file".into(),
        "writing" => "Writing the file".into(),
        "written" => "Checking the file".into(),
        "moving_location" => format!("Marking {name} as archived"),
        "taking_over" => "Opening the file".into(),
        "checking" => "Checking what the file holds".into(),
        "importing" => unpacking(module.unwrap_or_default(), facts),
        "claiming" => format!("Moving {name} to {computer}"),
        "activating" => format!("Starting {name} on {computer}"),
        "releasing" => format!(
            "Clearing {name} from {}",
            facts.source_computer.unwrap_or(computer)
        ),
        "cancelling" => format!("Cancelling: putting {name} back as it was"),
        _ => return None,
    })
}
