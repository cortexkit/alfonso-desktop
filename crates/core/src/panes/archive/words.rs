use chrono::Datelike;

use crate::clock::Zone;
use crate::phrases::{and_list, or_list};
use crate::wire::agent_details::WorkKind;
pub use crate::wire::archive::SAVE_COPY;
use crate::wire::archive::{Error, LockReason, Protection, Refusal};

use super::Suitability;

pub const ARCHIVED: &str = "Archived";
pub const SHOW_IN_FLEET: &str = "Show in Fleet";
/// In Fleet, while the archive files on this computer were never read
/// because reading them fails. The app goes on trying quietly.
pub const ARCHIVE_UNREAD: &str = "The archive on this computer couldn’t be read.";
pub const ARCHIVE_MORE: &str = "Archive…";
pub const ARCHIVE_INSTEAD: &str = "Archive instead";
pub const ARCHIVE_OFFER: &str = "It stops and is saved to one file. You can bring it back.";
pub const FINISH_FIRST: &str = "Finish or cancel these first";
pub const OPEN: &str = "Open";
pub const CHAT_OPEN: &str = "Its chat is open. Archiving closes it and saves its conversation.";
pub const AUTOMATIONS_REST: &str = "Its automations rest until it’s back. A reminder whose time passes meanwhile comes then, unless it’s more than a week late.";
pub const IN_THE_FILE: (&str, &[&str]) = (
    "In the file",
    &[
        "Its conversation",
        "Its board, with every lane and item",
        "Its open asks to you, and its reviews",
        "Its persona and settings",
        "The summaries and notes of its chats",
    ],
);
pub const NOT_IN_THE_FILE: (&str, &[&str]) = (
    "Not in the file",
    &[
        "Project memories. They stay with the project and are part of your regular backup.",
        "Its working folders. They belong to the project.",
    ],
);
pub const COMES_BACK: (&str, &[&str]) = (
    "Comes back",
    &[
        "Its conversation, where it left off",
        "Its board, its open asks and its reviews",
        "Its persona and settings",
        "The summaries and notes of its chats",
    ],
);
pub const PROJECT_MEMORIES: &str =
    "Project memories come from the project on this computer, not from the file.";
pub const BRING_BACK_WHERE_FILE_IS: &str =
    "Use Alfonso on the computer with the file, or open a saved copy here.";
pub const BRING_BACK: &str = "Bring back…";
pub const BRING_BACK_FROM_FILE: &str = "Bring back a Fonso from a file…";
pub const RETIRE: &str = "Retire…";
pub const DELETE_FILE: &str = "Delete the file";
pub const OPEN_FILE: &str = "Open the file";
pub const FILE: &str = "File";
pub const BROUGHT_BACK_TO: &str = "Brought back to";
pub const THIS_COMPUTER: &str = "This computer";
pub const CAN_COME_BACK_ON: &str = "Can come back on";
pub const LOCKED_TITLE: &str = "Bring a Fonso back from a file";
pub const LOCKED_FILE: &str = "Type its password to see which Fonso it holds.";
pub const OPEN_PASSWORD: &str =
    "The password is the one typed when the file was made. It isn’t saved anywhere.";
pub const PASSWORD: &str = "Password";
pub const AGAIN: &str = "Again";
pub const WRONG_PASSWORD: &str = "That password doesn’t open this file. Nothing was changed.";
pub const LOST_TICKET: &str =
    "Type the password again. The computer’s backup service restarted and forgot it.";
pub const COPY_FAILED: &str = "The file couldn’t be copied. Nothing was changed.";
pub const FILE_IN_USE: &str =
    "This file is in use by an archive or a bring-back. Try again when that ends.";
pub const DELETE_UNNAMED_WARNING: &str = "This may be the only copy. Deleting it can’t be undone.";
pub const REFUSED: &str = "This was refused, and nothing was changed.";
/// A request can still be in transit. Alfonso cannot tell whether the
/// computer is asking the person to verify their identity.
pub const RESTORE_REQUESTED: &str =
    "Waiting for a response. This computer may ask you to verify your identity.";
pub const RESTORE_UNCONFIRMED: &str =
    "Alfonso couldn’t confirm whether the restore started. Check Fleet before trying again.";
pub const RESTORE_ACCEPTED: &str =
    "This file has already been used for a restore. Check Fleet for the Fonso.";
pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close";
pub const BACK: &str = "Back";
pub const DONE: &str = "Done";
pub const TRY_AGAIN: &str = "Try again";
pub const CHECKING_PROTECTION: &str = "Checking how the file will be protected…";
pub const PROTECTION_UNANSWERED: &str =
    "This computer’s backup service didn’t answer, so the file’s protection isn’t known yet.";
/// Reads again how the computer that holds the Alfonso would protect the
/// file; it never starts the archive.
pub const CHECK_AGAIN: &str = "Check again";
/// Under an archive another computer made, beside where it was saved.
pub const NOT_IN_BACKUP: &str = "It is not in your nightly backup.";

/// An archive on the paired computer `holder`, which protects the file with
/// the account's backup keys.
pub fn remote_account_keys(holder: &str) -> String {
    format!(
        "The file will be saved on {holder}, protected with your account’s backup keys. This computer asks you to verify it\u{2019}s you."
    )
}

/// The paired computer `holder` would need a password, which never crosses
/// computers, so the archive is made there.
pub fn remote_password(holder: &str, name: &str) -> String {
    format!(
        "{holder} needs a password to protect this file. Open Alfonso on {holder} to archive {name} there."
    )
}

/// The paired computer `holder` didn't say how it would protect the file.
pub fn remote_protection_unknown(holder: &str) -> String {
    format!("Couldn’t check how {holder} will protect this file.")
}

/// Where an archive another computer made is kept.
pub fn saved_on(computer: &str) -> String {
    format!("Saved on {computer}.")
}

pub fn work_group_words(kind: WorkKind, count: usize) -> String {
    use WorkKind::*;
    let (one, many) = match kind {
        Worker | Unknown => (
            "piece of delegated work is running",
            "pieces of delegated work are running",
        ),
        Campaign => ("campaign is running", "campaigns are running"),
        Consult => ("consult is running", "consults are running"),
        Sidekick => ("sidekick is running", "sidekicks are running"),
        DeliveryReview => (
            "finished piece of work waits for its review",
            "finished pieces of work wait for its review",
        ),
        WorkerQuestion => (
            "question from its workers waits for an answer",
            "questions from its workers wait for an answer",
        ),
        ModuleWork => ("other task is running", "other tasks are running"),
    };
    format!("{count} {}", if count == 1 { one } else { many })
}

pub fn archive_button(name: &str) -> String {
    format!("Archive {name}")
}
pub fn archive_title(name: &str) -> String {
    format!("Archive {name}?")
}
pub fn archive_instead(name: &str) -> String {
    format!("You can archive {name} instead. It is saved to one file and can be brought back.")
}
pub fn archive_intro(name: &str, runner: &str) -> String {
    format!(
        "{name} stops and is saved to one file. You can bring it back on any of your computers that run {runner}."
    )
}
pub fn protection_words(protection: Protection) -> &'static str {
    match protection {
        Protection::AccountKeys => {
            "Protected with your account’s backup keys. The file opens only on your computers."
        }
        Protection::Password => {
            "This computer has no cloud backup, so the file is protected with a password. Anyone with the password can open the file. If you forget it, the file can’t be opened."
        }
    }
}
pub fn bring_back_title(name: &str) -> String {
    format!("Bring {name} back?")
}
pub fn bring_back_button(name: &str) -> String {
    format!("Bring {name} back")
}
pub fn older_file_title(name: &str) -> String {
    format!("This file can’t bring {name} back")
}
pub fn archived_on(when: &str, computer: &str) -> String {
    format!("Archived {when} on {computer}")
}
/// Where the archive was made, which does not establish where its file is now.
pub fn archive_age(when: Option<&str>, computer: Option<&str>) -> String {
    match (when, computer) {
        (Some(when), Some(computer)) => archived_on(when, computer),
        (Some(when), None) => format!("Archived {when}"),
        (None, Some(computer)) => format!("Archived on {computer}"),
        (None, None) => ARCHIVED.into(),
    }
}

pub fn archived_title(name: &str) -> String {
    format!("{name} is archived")
}

pub fn archived_notice(name: &str) -> String {
    format!("{}.", archived_title(name))
}

/// When the archive was made, and on which computer, without implying the
/// file is still there. A place can name the computer without giving a date.
pub fn archived_since(
    created_at: Option<i64>,
    computer: Option<&str>,
    now: i64,
    zone: Zone,
) -> Option<String> {
    let when = created_at.and_then(|ms| {
        let at = zone.at(ms)?;
        let now = zone.at(now)?;
        let format = if at.date_naive() == now.date_naive() {
            "%H:%M today"
        } else if at.year() == now.year() {
            "%-d %B"
        } else {
            "%-d %B %Y"
        };
        Some(at.format(format).to_string())
    });
    match (when, computer) {
        (Some(when), computer) => Some(archived_fact(&format!("Since {when}"), computer)),
        (None, Some(computer)) => Some(archive_age(None, Some(computer))),
        (None, None) => None,
    }
}

pub fn archived_fact(when: &str, computer: Option<&str>) -> String {
    match computer {
        Some(computer) => format!("{when}, on {computer}"),
        None => when.into(),
    }
}
pub fn file_from(when: &str) -> String {
    format!("A file from {when}")
}
pub fn password_file(when: &str, size: &str) -> String {
    format!("{} · {size} · protected with a password", file_from(when))
}
pub fn this_computer(computer: &str) -> String {
    format!("{computer}, this computer")
}
pub fn file_location(computer: &str) -> String {
    format!("The file is on {computer}.")
}
pub fn copy_saved(when: &str) -> String {
    format!("A copy was saved {when}.")
}
pub fn saving_copy(percent: u8) -> String {
    format!("Saving a copy… {percent}%")
}
pub fn copy_saved_to(path: &str) -> String {
    format!("A copy was saved to {path}.")
}
pub fn copy_note(name: &str) -> String {
    format!(
        "Save a copy somewhere else to be safe. You find {name} under Archived in the Fleet place."
    )
}
pub fn delete_warning(name: &str) -> String {
    format!(
        "This may be the only copy of {name}. An older file can’t bring {name} back. Deleting it can’t be undone."
    )
}

pub struct ModuleWords<'a> {
    pub id: &'a str,
    pub display: &'a str,
    pub archive_part: Option<&'a str>,
}

/// A file may name its source computer but a refusal may name a different
/// holder. Do not substitute the source for that holder.
pub struct Facts<'a> {
    pub name: &'a str,
    pub computer: &'a str,
    pub source_computer: Option<&'a str>,
    pub holder_name: Option<&'a str>,
    pub modules: &'a [ModuleWords<'a>],
}

impl Facts<'_> {
    pub(super) fn module<'a>(&'a self, id: &'a str) -> &'a str {
        self.modules
            .iter()
            .find(|module| module.id == id)
            .map_or(id, |module| module.display)
    }

    pub(super) fn part(&self, id: &str) -> Option<&str> {
        self.modules
            .iter()
            .find(|module| module.id == id)?
            .archive_part
    }
}

pub fn compatible_computers(computers: &[&str]) -> Option<String> {
    (!computers.is_empty()).then(|| and_list(computers))
}

pub fn target_title(name: &str, suitability: Suitability) -> Option<String> {
    match suitability {
        Suitability::DifferentRunner => Some(format!("{name} can’t come back on this computer")),
        Suitability::VersionPairUntested => {
            Some(format!("{name} can’t come back on this computer yet"))
        }
        _ => None,
    }
}

pub fn target_words(
    name: &str,
    runner: &str,
    suitability: Suitability,
    computers: &[&str],
) -> Option<String> {
    let mut line = match suitability {
        Suitability::DifferentRunner => {
            format!("{name} runs on {runner}, and this computer doesn’t run {runner}.")
        }
        Suitability::VersionPairUntested => format!(
            "This computer runs a different version of {runner} from the one {name} was saved with, and moving a conversation between those two versions isn’t tested yet."
        ),
        Suitability::Unknown => {
            return Some(format!(
                "This computer can’t tell yet which computers can take {name} back. Bringing it back checks again."
            ));
        }
        _ => return None,
    };
    if !computers.is_empty() {
        line.push_str(&format!(" Bring it back on {}.", or_list(computers)));
    }
    Some(line)
}

fn lock_words(reason: LockReason) -> &'static str {
    match reason {
        LockReason::Password => WRONG_PASSWORD,
        LockReason::Account => {
            "This file was made for another account, or with keys this computer doesn’t have, so it can’t be opened here."
        }
        LockReason::Damaged => "This file is damaged and can’t be opened. Nothing was changed.",
        LockReason::ProtectionUnavailable => "This computer can’t open files protected this way.",
        LockReason::Unknown => REFUSED,
    }
}

pub fn locked_row_words(reason: LockReason) -> &'static str {
    match reason {
        LockReason::Password => LOCKED_FILE,
        other => lock_words(other),
    }
}

fn unreadable(reason: Option<&str>) -> LockReason {
    match reason {
        Some("password") => LockReason::Password,
        Some("account") => LockReason::Account,
        Some("damaged") => LockReason::Damaged,
        Some("protection_unavailable") => LockReason::ProtectionUnavailable,
        _ => LockReason::Unknown,
    }
}

pub fn asks_for_password_again(refusal: &Refusal) -> bool {
    refusal.code == "archive_ticket_unknown"
        || (refusal.code == "archive_unreadable" && refusal.reason() == Some("password"))
}

pub fn refusal_words(refusal: &Refusal, facts: &Facts<'_>) -> String {
    let name = facts.name;
    let computer = facts.computer;
    let module = |key| refusal.detail.as_ref()?.get(key)?.as_str();
    match refusal.code.as_str() {
        "cancel_too_late" => format!("It’s too late to cancel: {name} is already being moved."),
        "unknown_cut" => "This computer has no record of that archive any more.".into(),
        "archive_label_unavailable" => "Which computers can take it back shows once its password opens the file.".into(),
        "archive_unreadable" => lock_words(unreadable(refusal.reason())).into(),
        "archive_plan_unreadable" | "cut_author_mismatch" => lock_words(LockReason::Damaged).into(),
        "archive_protection_unavailable" => lock_words(LockReason::ProtectionUnavailable).into(),
        "archive_not_found" => "This file is no longer on this computer.".into(),
        "archive_ticket_unknown" => LOST_TICKET.into(),
        "archive_agent_mismatch" => "This file doesn’t hold the Fonso its label names, so it can’t be brought back. Nothing was changed.".into(),
        "restore_runner_missing" => {
            let missing = refusal.detail.as_ref().and_then(|d| d.get("missing")?.as_array()).into_iter().flatten();
            let names = missing.filter(|row| row.get("optional").and_then(|flag| flag.as_bool()) == Some(false))
                .filter_map(|row| Some(facts.module(row.get("module")?.as_str()?))).collect::<Vec<_>>();
            if names.is_empty() { REFUSED.into() } else {
                format!("{computer} lacks {}, which {name} needs. Nothing was changed.", and_list(&names))
            }
        }
        "diverged" => format!("{name} has changed on {computer} since this file was made, so the file can’t replace it. Nothing was changed."),
        "restore_lost" => format!("Another computer brought {name} back first. It runs there now."),
        "archive_superseded" => match facts.holder_name {
            Some(holder) => format!("This file is older than {name} is now, so it can’t replace it. {name} runs on {holder}."),
            None => format!("This file is older than {name} is now, so it can’t replace it."),
        },
        "receiver_disk_full" | "disk_full" => format!("{computer} doesn’t have enough free disk space for this file."),
        "verify_failed" => "The finished file didn’t pass its check. Try again.".into(),
        "interrupted" => "It was interrupted before the file was finished. Try again.".into(),
        // Backup & Restore says itself which part of the chat is gone, or can't
        // be trusted, and what helps.
        "cut_history_lost" | "cut_history_untrusted" => module("message")
            .map(str::trim)
            .filter(|said| !said.is_empty())
            .unwrap_or(REFUSED)
            .into(),
        "archive_in_use" => FILE_IN_USE.into(),
        // Files left by an interrupted archive can't be cleaned up yet.
        "unavailable" => "This computer can’t work with archives right now. Nothing was changed. Try again in a minute.".into(),
        "agent_archived" => format!("{name} is already archived."),
        "agent_busy" => {
            let busy = crate::wire::agent_move::Busy::of(&refusal.code, refusal.detail.as_ref());
            busy.and_then(|busy| busy.yours_to_settle(name, "try again"))
                .unwrap_or_else(|| format!("{name} is in the middle of a turn. Try again when it ends."))
        }
        "delegated_work_open" => FINISH_FIRST.into(),
        "held_elsewhere" => {
            let holder = module("holder_name").or(facts.holder_name).unwrap_or("another computer");
            format!("{name} lives on {holder}. Archive it from there.")
        }
        "move_in_progress" => format!("{name} is moving between computers. Try again when that ends."),
        "archive_format_unconfirmed" => {
            let service = module("module_id")
                .and_then(|id| facts.modules.iter().find(|row| row.id == id).map(|row| row.display).or_else(|| crate::module_names::plain(id)))
                .unwrap_or("A part of CortexKit");
            format!("{service} couldn’t confirm the archive format. Check for updates before trying again.")
        }
        "archive_runner_unready" | "participant_unavailable" => match module("module") {
            Some(id) => format!("{} can’t archive Fonsos yet, so {name} can’t be archived.", facts.module(id)),
            None => "A part of CortexKit on this computer can’t archive Fonsos yet.".into(),
        },
        "hub_moving" | "claim_unavailable" | "claim_integrity_failed" => format!("This computer can’t confirm where {name} lives right now. Try again in a minute."),
        "location_moved" => format!("{name} moved while it was being archived, so it wasn’t archived. It runs as before."),
        "gone" | "unknown_agent" => "This Fonso no longer exists.".into(),
        "move_cap" => "Four moves or archives are already running. Try again when one ends.".into(),
        "caller_forbidden" | "flow_scope_not_admitted" => "Archiving and bringing back work only in the app on the computer itself.".into(),
        "operator_declined" => "You declined, so nothing was changed.".into(),
        "operator_presence_unavailable" => "This computer couldn’t ask you to verify it’s you, so nothing was changed.".into(),
        "operator_approval_stale" => "Something changed in the meantime, so nothing was changed. Try again.".into(),
        _ => REFUSED.into(),
    }
}

pub fn refusal_words_with_prompt(
    refusal: &Refusal,
    facts: &Facts<'_>,
    prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
) -> String {
    let first = refusal_words(refusal, facts);
    if crate::wire::projects::cannot_ask(&refusal.code, refusal.detail.as_ref()) {
        return crate::wire::projects::cannot_ask_words(&first, prompt).into_owned();
    }
    first
}

pub fn delete_result_words(
    error: &Error,
    facts: &Facts<'_>,
    prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
) -> String {
    match error {
        Error::Refused(r) => refusal_words_with_prompt(r, facts, prompt),
        _ if error.may_have_landed() => {
            "Couldn’t tell whether the file was deleted. Check the archive list.".into()
        }
        _ => "Couldn’t send the request. The file wasn’t deleted.".into(),
    }
}

pub fn transfer_error_words(error: &Error, facts: &Facts<'_>) -> String {
    match error {
        Error::Refused(refusal)
            if matches!(
                refusal.code.as_str(),
                "archive_unreadable"
                    | "archive_not_found"
                    | "receiver_disk_full"
                    | "caller_forbidden"
                    | "unavailable"
            ) =>
        {
            refusal_words(refusal, facts)
        }
        _ => COPY_FAILED.into(),
    }
}
