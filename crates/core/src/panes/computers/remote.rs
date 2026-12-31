use crate::gate::{Operation, Press};
use crate::wire::Op;
use crate::wire::computers::Inventory;
use crate::wire::remote_pairing::{
    Candidate, Class, Decision, Failure, Refusal, RemotePairing, State, Write, WriteStatus,
};

use super::actions::SYSTEM_PROMPT;
use super::platform;

/// Adding a device to another computer, shown on that computer's card.
pub struct Adding {
    /// The fingerprint of the computer receiving the device.
    pub target: String,
    /// The device chooser or the attempt that followed it.
    pub step: AddStep,
}

/// The step reached in adding a device.
pub enum AddStep {
    /// The device chooser is open.
    Picking {
        /// The position picked in the list.
        at: usize,
    },
    /// The device was picked and an attempt has been requested.
    Started {
        /// The name of the picked device, for the instructions and result.
        device: String,
        /// The kind of device, for explaining a permission refusal.
        class: Class,
    },
}

impl Adding {
    /// Opens the chooser at the first device.
    pub fn choose(target: &str) -> Self {
        Self {
            target: target.into(),
            step: AddStep::Picking { at: 0 },
        }
    }

    /// Whether the chooser still shows rather than an attempt.
    pub fn picking(&self) -> bool {
        matches!(self.step, AddStep::Picking { .. })
    }

    /// Whether another device can be picked yet: first put away the chooser
    /// or wait for the attempt to end.
    pub fn open(&self, state: &RemotePairing) -> bool {
        self.picking() || !ended(state)
    }

    /// Moves the choice in the device list, returning false outside the chooser.
    pub fn move_pick(&mut self, by: isize, state: &RemotePairing) -> bool {
        let AddStep::Picking { at } = &mut self.step else {
            return false;
        };
        let count = state.candidates.as_deref().unwrap_or_default().len();
        if count > 0 {
            let last = count as isize - 1;
            *at = match by {
                isize::MIN => 0,
                isize::MAX => last as usize,
                by => (*at as isize + by).clamp(0, last) as usize,
            };
        }
        true
    }

    /// The candidate clicked, or the one chosen by the keyboard.
    pub fn pick<'a>(
        &self,
        index: Option<usize>,
        state: &'a RemotePairing,
    ) -> Option<&'a Candidate> {
        let AddStep::Picking { at } = self.step else {
            return None;
        };
        state.candidates.as_ref()?.get(index.unwrap_or(at))
    }

    /// The request to open an attempt for this candidate on the chosen computer.
    pub fn open_attempt(&self, device: &Candidate) -> AttemptWrite {
        AttemptWrite {
            operation: Operation {
                kind: "callosum.remote_pairing_open",
                target: format!("{}/{}", self.target, device.fingerprint),
                choice: class_word(device.class).into(),
            },
            write: Write::Open {
                target: self.target.clone(),
                device: device.fingerprint.clone(),
                class: device.class,
            },
        }
    }

    /// Remembers the device once a press has authorized opening its attempt.
    pub fn picked(&mut self, device: &Candidate) {
        self.step = AddStep::Started {
            device: candidate_name(device).spoken(),
            class: device.class,
        };
    }
}

/// How the chooser names each kind of device.
pub fn class_word(class: Class) -> &'static str {
    match class {
        Class::Phone => "Phone",
        Class::App => "Desktop app",
    }
}

fn candidate_name(device: &Candidate) -> super::DeviceName {
    let class = match device.class {
        Class::Phone => "phone",
        Class::App => "app",
    };
    super::device_name(Some(&device.name), &device.fingerprint, class)
}

/// The parts of a device row in the chooser, with the keyboard pick marked.
pub struct Choice<'a> {
    /// The device as the computer reported it.
    pub device: &'a Candidate,
    pub name: String,
    /// The row's spoken label.
    pub label: String,
    /// Kind, platform and short pairing fingerprint.
    pub summary: String,
    /// Whether Enter picks this row.
    pub picked: bool,
    /// Where the device stands in the chooser.
    pub index: usize,
}

/// The device list as far as it has been read.
pub enum Choices<'a> {
    /// The devices to draw, in the computer's order.
    List(Vec<Choice<'a>>),
    /// The line to show before the list has arrived, or when there is no choice.
    Message(Line),
}

/// The question and contents on the device chooser.
pub fn chooser<'a>(target: &str, at: usize, state: &'a RemotePairing) -> (String, Choices<'a>) {
    let question = format!("Choose a phone or app to add to {target}.");
    let choices = match (&state.candidates, &state.candidates_failure) {
        (Some(list), _) if !list.is_empty() => Choices::List(
            list.iter()
                .enumerate()
                .map(|(index, device)| {
                    let name = candidate_name(device);
                    let label = format!("Add {} to {target}", name.spoken());
                    let system = platform(&device.platform);
                    let summary = match name.short_id {
                        Some(id) => format!("{id} · {system}"),
                        None => format!(
                            "{} · {system} · {}",
                            class_word(device.class),
                            device.short_fingerprint
                        ),
                    };
                    Choice {
                        device,
                        index,
                        picked: index == at,
                        name: name.title,
                        label,
                        summary,
                    }
                })
                .collect(),
        ),
        (Some(_), _) => Choices::Message(Line::soft("No phones or apps on this account to add.")),
        (None, Some(failure)) => Choices::Message(Line::danger(refusal_words(failure, false))),
        (None, None) => Choices::Message(Line::soft("Reading this account’s phones and apps…")),
    };
    (question, choices)
}

/// The keyboard instructions shown beneath a nonempty chooser.
pub const CHOOSER_KEYS: &str = if cfg!(target_os = "macos") {
    "↑↓ choose, Return adds, Esc cancels."
} else {
    "↑↓ choose, Enter adds, Esc cancels."
};

/// A remote pairing request and the exact change its press authorizes.
pub struct AttemptWrite {
    /// What the person's press authorizes at the input gate.
    pub operation: Operation,
    /// What the app sends after it has that authorization.
    pub write: Write,
}

/// What pressing an answer to the pairing code may do.
pub enum AnswerPress {
    /// No code can be answered by this press.
    Ignore,
    /// Ask for another press before confirming the code.
    Arm,
    /// Ask the input gate to authorize answering the code.
    Send(AttemptWrite),
}

/// Whether the daemon has sent a code rather than another step of the attempt.
pub fn has_code(state: &RemotePairing) -> bool {
    matches!(
        state.notice.as_ref().map(|n| &n.state),
        Some(State::Code { .. })
    )
}

/// Declining takes one press; confirming arms first on a direct press. An
/// assistive one needs no arming: the computer asks the person before the
/// gate lets it through.
pub fn answer_press(
    state: &RemotePairing,
    matches: bool,
    armed: bool,
    press: Press,
) -> AnswerPress {
    let Some(attempt) = &state.attempt_id else {
        return AnswerPress::Ignore;
    };
    if !has_code(state) || answering(state) || press == Press::Refused {
        return AnswerPress::Ignore;
    }
    if matches && !armed && press == Press::Direct {
        return AnswerPress::Arm;
    }
    AnswerPress::Send(AttemptWrite {
        operation: Operation {
            kind: "callosum.remote_pairing_confirm",
            target: attempt.clone(),
            choice: if matches { "confirm" } else { "decline" }.into(),
        },
        write: Write::Confirm {
            attempt_id: attempt.clone(),
            decision: if matches {
                Decision::Confirm
            } else {
                Decision::Decline
            },
        },
    })
}

/// What Cancel may do in the current step.
pub enum CancelPress {
    /// There is no attempt to cancel.
    Ignore,
    /// Close the chooser without sending anything.
    CloseChooser,
    /// Ask the input gate to authorize cancelling the attempt.
    Send(AttemptWrite),
}

/// Closes the chooser locally, or names the attempt to cancel once known.
pub fn cancel_press(adding: Option<&Adding>, state: &RemotePairing) -> CancelPress {
    let Some(adding) = adding else {
        return CancelPress::Ignore;
    };
    if adding.picking() {
        return CancelPress::CloseChooser;
    }
    let Some(attempt) = state.attempt_id.as_ref().filter(|_| !ended(state)) else {
        return CancelPress::Ignore;
    };
    CancelPress::Send(AttemptWrite {
        operation: Operation {
            kind: "callosum.remote_pairing_cancel",
            target: attempt.clone(),
            choice: "cancel".into(),
        },
        write: Write::Cancel {
            attempt_id: attempt.clone(),
        },
    })
}

/// Check again may follow a started attempt when updates are not already coming.
pub fn check_again(adding: Option<&Adding>, state: &RemotePairing) -> bool {
    adding.is_some_and(|adding| !adding.picking()) && !state.watching()
}

/// Whether the attempt has ended or never got going.
pub fn ended(state: &RemotePairing) -> bool {
    if state
        .notice
        .as_ref()
        .is_some_and(|notice| notice.state.terminal())
        || state.watch_failure.is_some()
    {
        return true;
    }
    state.attempt_id.is_none()
        && matches!(
            state.last_write(Op::CallosumRemotePairingOpen),
            Some((_, WriteStatus::Answered(Err(_))))
        )
}

fn answering(state: &RemotePairing) -> bool {
    matches!(state.last_write(Op::CallosumRemotePairingConfirm),
        Some((Write::Confirm { attempt_id, .. }, WriteStatus::Sending))
            if Some(attempt_id) == state.attempt_id.as_ref())
}

fn answered_here(state: &RemotePairing) -> Option<Decision> {
    match state.last_write(Op::CallosumRemotePairingConfirm) {
        Some((
            Write::Confirm {
                attempt_id,
                decision,
            },
            _,
        )) if Some(attempt_id) == state.attempt_id.as_ref() => Some(*decision),
        _ => None,
    }
}

fn cancelled_here(state: &RemotePairing) -> bool {
    matches!(state.last_write(Op::CallosumRemotePairingCancel),
        Some((Write::Cancel { attempt_id }, _)) if Some(attempt_id) == state.attempt_id.as_ref())
}

/// Names this computer in the optional instructions for a computer without the app.
pub fn this_computer_in_a_command(inventory: Option<&Inventory>) -> Option<String> {
    let inventory = inventory?;
    let plain = |name: &&String| {
        !name.is_empty()
            && !name
                .chars()
                .any(|c| c.is_control() || matches!(c, '"' | '$' | '`' | '\\' | '!' | '%'))
    };
    match inventory.name.as_ref().filter(plain) {
        Some(name) => Some(format!("\"{name}\"")),
        None => inventory.fingerprint.clone(),
    }
}

/// The emphasis of a line on the pairing panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// An instruction or success.
    Main,
    /// A status or ordinary result.
    Soft,
    /// A time or a hint.
    Quiet,
    /// A refusal or missing reply.
    Danger,
}

/// A line of instructions, result or other status on the pairing panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The line's words for the person.
    pub words: String,
    /// How the line stands out from its neighbours.
    pub tone: Tone,
}

impl Line {
    fn soft(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            tone: Tone::Soft,
        }
    }

    fn danger(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            tone: Tone::Danger,
        }
    }
}

/// The action named by a button on the attempt panel.
#[derive(Clone, Copy)]
pub enum Action {
    /// Confirm that the codes match, after a second direct press.
    Match,
    /// Decline because the codes do not match.
    Mismatch,
    /// Close the chooser or cancel the attempt.
    Cancel,
    /// Put away the result.
    Done,
    /// Check how an attempt ended without sending again.
    Check,
}

/// A button offered on the attempt panel.
pub struct Button {
    /// The words the button and its spoken label show.
    pub label: &'static str,
    /// What pressing the button asks to do.
    pub action: Action,
}

impl Action {
    /// The resting button, before a press may have changed its label.
    pub fn button(self) -> Button {
        let label = match self {
            Self::Match => "They match",
            Self::Mismatch => "They don’t match",
            Self::Cancel => "Cancel",
            Self::Done => "Done",
            Self::Check => "Check again",
        };
        Button {
            label,
            action: self,
        }
    }
}

/// An ordered part of the attempt panel.
pub enum Part {
    /// A line of instructions, status, result or refusal.
    Line(Line),
    /// The six digits to compare, formatted as the daemon sent them.
    Code(String),
    /// Controls offered together in one row.
    Buttons(Vec<Button>),
}

fn buttons<const N: usize>(actions: [Action; N]) -> Part {
    Part::Buttons(actions.into_iter().map(Action::button).collect())
}

fn words(words: impl Into<String>, tone: Tone) -> Part {
    Part::Line(Line {
        words: words.into(),
        tone,
    })
}

/// Time left to answer a code, in minutes and seconds, rounded up.
pub fn countdown(deadline_ms: i64, now_ms: i64) -> String {
    let left = ((deadline_ms - now_ms).max(0) + 999) / 1000;
    format!("{}:{:02}", left / 60, left % 60)
}

/// What an attempt shows after the person picked a device.
pub fn started(
    (device, class): (&str, Class),
    (target, here): (&str, Option<&str>),
    state: &RemotePairing,
    match_armed: bool,
    now_ms: i64,
) -> Vec<Part> {
    use Action::{Cancel, Check, Done, Match, Mismatch};
    use Tone::{Danger, Main, Quiet, Soft};

    let asking = || words(format!("Asking {target} to open a pairing window…"), Soft);
    let opened = state.last_write(Op::CallosumRemotePairingOpen);
    // The open was refused or its answer lost, before any attempt existed.
    if state.attempt_id.is_none() {
        return match opened {
            Some((_, WriteStatus::Answered(Err(Failure::OutcomeUnknown)))) => vec![
                words(
                    format!("No answer came back from {target}. Adding may have started."),
                    Soft,
                ),
                buttons([Check, Done]),
            ],
            Some((_, WriteStatus::Answered(Err(failure)))) => vec![
                words(refusal_words(failure, false), Danger),
                buttons([Done]),
            ],
            _ => vec![asking()],
        };
    }
    let Some(notice) = &state.notice else {
        return match &state.watch_failure {
            Some(failure) => vec![
                words(refusal_words(failure, false), Danger),
                buttons([Check, Done]),
            ],
            None => vec![asking(), buttons([Cancel])],
        };
    };
    let ended_words = |text: String, good: bool| {
        vec![words(text, if good { Main } else { Soft }), buttons([Done])]
    };
    let mut body = match &notice.state {
        State::Idle | State::Open => vec![asking(), buttons([Cancel])],
        State::Connecting => vec![
            words(
                format!("Waiting for {device} to connect to {target}…"),
                Soft,
            ),
            buttons([Cancel]),
        ],
        State::Code {
            code,
            confirm_by_ms,
        } => {
            let answering = answering(state);
            let label = if answering {
                "Confirming…"
            } else if match_armed {
                "Press again: they match"
            } else {
                Match.button().label
            };
            let deadline = i64::try_from(*confirm_by_ms).unwrap_or(i64::MAX);
            vec![
                words(format!("Check that {device} shows the same code."), Main),
                Part::Code(code.clone()),
                Part::Buttons(vec![
                    Button {
                        action: Match,
                        label,
                    },
                    Mismatch.button(),
                    Cancel.button(),
                ]),
                words(
                    if answering {
                        SYSTEM_PROMPT.into()
                    } else {
                        format!("Answer within {}.", countdown(deadline, now_ms))
                    },
                    Quiet,
                ),
            ]
        }
        State::Cancelling => vec![words("Cancelling…", Soft)],
        State::Granted => ended_words(format!("Added {device} to {target}."), true),
        State::Declined => ended_words(
            if answered_here(state) == Some(Decision::Decline) {
                "You said the codes don’t match. Nothing was added.".into()
            } else {
                format!("The codes weren’t confirmed on {device} or {target}. Nothing was added.")
            },
            false,
        ),
        State::Expired if cancelled_here(state) => {
            ended_words("Adding cancelled. Nothing was added.".into(), false)
        }
        State::Expired => ended_words(
            "The time to confirm ran out. Nothing was added.".into(),
            false,
        ),
        State::Failed => ended_words(
            failed_words(
                notice.reason.as_deref(),
                notice.retry_after_s,
                (target, here),
                class,
            ),
            false,
        ),
        State::ResultUnknown => vec![
            words(
                // The same words pairing with every computer at once shows for
                // this state (`one_step.rs`), so both ways read alike.
                format!(
                    "{target}\u{2019}s answer didn\u{2019}t arrive, so it isn\u{2019}t known whether \
                     {device} was added."
                ),
                Soft,
            ),
            buttons([Check, Done]),
        ],
        State::Other(word) => vec![
            words(format!("{}…", word.replace('_', " ")), Soft),
            buttons([Cancel]),
        ],
    };
    // An answer or a cancel the person sent that didn't go through.
    for op in [
        Op::CallosumRemotePairingConfirm,
        Op::CallosumRemotePairingCancel,
    ] {
        if let Some((_, WriteStatus::Answered(Err(failure)))) = state.last_write(op)
            && !notice.state.terminal()
        {
            body.push(words(refusal_words(failure, false), Danger));
            if *failure == Failure::OutcomeUnknown {
                body.push(buttons([Check]));
            }
        }
    }
    body
}

/// Why this computer's side of confirming this app for `target` ended
/// before any code was compared: Callosum refused to open the attempt, or
/// the attempt failed. The words are the ones adding a device shows, so a
/// computer that doesn't let this one add apps names the command that
/// changes that. `None` while the attempt goes on, or when it ended in a
/// way the app's own side reports as well.
pub fn confirming_failed(
    state: &RemotePairing,
    (target, here): (&str, Option<&str>),
) -> Option<String> {
    let Some(attempt) = state.attempt_id.as_ref() else {
        return match state.last_write(Op::CallosumRemotePairingOpen) {
            // A lost answer may still have opened the attempt.
            Some((_, WriteStatus::Answered(Err(Failure::OutcomeUnknown)))) => None,
            Some((_, WriteStatus::Answered(Err(failure)))) => Some(refusal_words(failure, false)),
            _ => None,
        };
    };
    let notice = state.notice.as_ref()?;
    match &notice.state {
        State::Failed if notice.attempt_id.as_ref() == Some(attempt) => Some(failed_words(
            notice.reason.as_deref(),
            notice.retry_after_s,
            (target, here),
            Class::App,
        )),
        _ => None,
    }
}

/// Whether [`confirming_failed`] is because the computer doesn't let this one
/// add devices, which a command on that computer changes. Callosum gives one
/// code for it, whether it was never allowed, was declined or was withdrawn.
/// Its refusal of a kind of device it can't add at all
/// (`fed_class_not_allowed`) is another one, which no such command helps.
pub fn not_allowed(state: &RemotePairing) -> bool {
    match state.attempt_id.as_ref() {
        None => matches!(
            state.last_write(Op::CallosumRemotePairingOpen),
            Some((
                _,
                WriteStatus::Answered(Err(Failure::Refused(Refusal::NotAllowed)))
            ))
        ),
        Some(attempt) => state.notice.as_ref().is_some_and(|notice| {
            notice.state == State::Failed
                && notice.attempt_id.as_ref() == Some(attempt)
                && notice.reason.as_deref() == Some("fed_not_allowed")
        }),
    }
}

/// Why a write didn’t go through, for the control that sent it.
pub(crate) fn refusal_words(failure: &Failure, widening: bool) -> String {
    match failure {
        Failure::Refused(Refusal::Unconfirmed(sentence)) => sentence.clone(),
        Failure::Refused(Refusal::ConfirmationRefused) if widening => {
            "Not changed: verifying it\u{2019}s you didn\u{2019}t complete.".into()
        }
        Failure::Refused(Refusal::ConfirmationBackoff { retry_after_ms }) => match retry_after_ms {
            Some(ms) => format!(
                "Too many confirmations in a row. Try again in {} s.",
                ms.div_ceil(1000)
            ),
            None => "Too many confirmations in a row. Try again shortly.".into(),
        },
        Failure::Refused(Refusal::NotPaired) => {
            "That computer is no longer paired with this one.".into()
        }
        Failure::Refused(Refusal::NotAllowed) if widening => {
            "This phone has no vault hold to clear.".into()
        }
        Failure::Refused(Refusal::PairingExpired) => "That attempt has already ended.".into(),
        Failure::Refused(Refusal::PairingBusy) => {
            "Another pairing is under way. Try again when it ends.".into()
        }
        Failure::Refused(Refusal::TargetUnavailable) => {
            "That computer isn’t connected for this right now.".into()
        }
        Failure::Refused(Refusal::NotAuthorized) => concat!(
            crate::module_name!(CALLOSUM),
            " takes this only from an app on this computer."
        )
        .into(),
        Failure::Refused(Refusal::Other(code)) => {
            format!(
                concat!(crate::module_name!(CALLOSUM), " refused it ({})."),
                code.replace('_', " ")
            )
        }
        Failure::Refused(Refusal::WriteBusy) => crate::wire::BUSY_WRITE.into(),
        Failure::Refused(Refusal::WriteRefused) => "This computer refused it.".into(),
        Failure::Refused(_) => concat!(crate::module_name!(CALLOSUM), " refused it.").into(),
        Failure::Unavailable => concat!(
            crate::module_name!(CALLOSUM),
            " can\u{2019}t be reached right now."
        )
        .into(),
        Failure::Unreadable => concat!(
            crate::module_name!(CALLOSUM),
            " sent an answer this app can\u{2019}t read."
        )
        .into(),
        Failure::OutcomeUnknown => "No answer came back. It may have gone through.".into(),
        Failure::WatchEnded => "Updates stopped before the result arrived.".into(),
    }
}

/// How Callosum's reason for a failed attempt to add a device of `class`
/// reads. The receiving computer refuses when it doesn't let this one add
/// devices at all, or not of this kind; only it can change that.
fn failed_words(
    reason: Option<&str>,
    retry_after_s: Option<u64>,
    (target, here): (&str, Option<&str>),
    class: Class,
) -> String {
    let (kind, flag, other) = match class {
        Class::Phone => ("phones", "phone", "desktop apps"),
        Class::App => ("desktop apps", "app", "phones"),
    };
    match reason {
        // The target let this computer add the kind, but has no access list
        // for it yet (almost always), so nothing it would admit has been
        // said; a different change fixes it there than for `fed_not_allowed`.
        Some("fed_class_not_allowed") => format!(
            "{target} has no access list for {kind} yet. On {target}, run \
             `ck callosum remote-pair set-profile --class {flag} --profile <list>`; \
             `ck callosum remote-pair devices` there names the lists."
        ),
        Some("fed_not_allowed") => {
            let screen = format!(
                "{target} doesn\u{2019}t let this computer add {kind}. On {target}, open \
                 Computers, pick this computer and turn on adding {kind}"
            );
            // The target may have no desktop app, so the command does the
            // same there. It replaces what this computer may add rather than
            // adding to it, and this computer can't see that set, so the line
            // says how to keep the other kind.
            match here {
                Some(here) => format!(
                    "{screen}, or run `ck callosum remote-pair allow {here} --classes {flag}` \
                     there. Use `--classes phone,app` if it should keep adding {other} too."
                ),
                None => format!("{screen}."),
            }
        }
        Some("fed_pairing_busy") => match retry_after_s {
            Some(s) => format!(
                "{target} has had too many pairing attempts this hour. Try again in {} min.",
                s.div_ceil(60)
            ),
            None => format!("{target} is busy with another pairing. Try again later."),
        },
        Some("fed_target_unavailable") => {
            format!("{target} isn\u{2019}t connected for this right now. Nothing was added.")
        }
        Some(other) => format!(
            "Adding failed: {}. Nothing was added.",
            other.trim_start_matches("fed_").replace('_', " ")
        ),
        None => "Adding failed. Nothing was added.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A computer that doesn't let this one add devices says how to change
    /// that there, and the hourly limit says when to try again.
    #[test]
    fn a_failed_attempt_says_what_to_do() {
        let words = failed_words(Some("fed_not_allowed"), None, ("Studio", None), Class::App);
        assert_eq!(
            words,
            "Studio doesn\u{2019}t let this computer add desktop apps. On Studio, open \
             Computers, pick this computer and turn on adding desktop apps."
        );
        // Allowed, but with no access list for the kind on the target: the
        // line says to set one there, not to allow what already is.
        assert_eq!(
            failed_words(
                Some("fed_class_not_allowed"),
                None,
                ("Test VM", Some("\"mac-garden\"")),
                Class::App
            ),
            "Test VM has no access list for desktop apps yet. On Test VM, run \
             `ck callosum remote-pair set-profile --class app --profile <list>`; \
             `ck callosum remote-pair devices` there names the lists."
        );
        // With this computer's name, the line also gives the command for a
        // computer without the desktop app, and how to keep the other kind,
        // since the command replaces what this computer may add.
        let words = failed_words(
            Some("fed_not_allowed"),
            None,
            ("Studio", Some("\"Ada\u{2019}s Air\"")),
            Class::Phone,
        );
        assert!(
            words.ends_with(
                "or run `ck callosum remote-pair allow \"Ada\u{2019}s Air\" --classes phone` \
                 there. Use `--classes phone,app` if it should keep adding desktop apps too."
            ),
            "{words}"
        );
        assert_eq!(
            failed_words(
                Some("fed_pairing_busy"),
                Some(1800),
                ("Studio", None),
                Class::Phone
            ),
            "Studio has had too many pairing attempts this hour. Try again in 30 min."
        );
    }

    /// Why the person's confirmation is missing shows in Callosum's own
    /// sentence, for every control that sends such a write; without one the
    /// words stay as they were.
    #[test]
    fn a_missing_confirmation_shows_callosums_sentence() {
        let said = "You declined a moment ago, so this computer didn’t ask again. Try again in 5 \
                    seconds. No change was made.";
        for widening in [true, false] {
            assert_eq!(
                refusal_words(
                    &Failure::Refused(Refusal::Unconfirmed(said.into())),
                    widening
                ),
                said
            );
        }
        let refused = |refusal, widening| refusal_words(&Failure::Refused(refusal), widening);
        assert_eq!(
            refused(Refusal::ConfirmationRefused, true),
            "Not changed: verifying it\u{2019}s you didn\u{2019}t complete."
        );
        assert_eq!(
            refused(Refusal::ConfirmationRefused, false),
            "Connected Devices refused it."
        );
        for (retry_after_ms, words) in [
            (
                Some(4200),
                "Too many confirmations in a row. Try again in 5 s.",
            ),
            (None, "Too many confirmations in a row. Try again shortly."),
        ] {
            assert_eq!(
                refused(Refusal::ConfirmationBackoff { retry_after_ms }, true),
                words
            );
        }
    }

    /// Only a refused open or a failed attempt lets the confirming computer
    /// end the app's pairing. If the answer was lost or the attempt is still
    /// going, the app decides when it ends.
    #[test]
    fn confirming_an_app_fails_on_a_refused_open_or_a_failed_attempt() {
        use crate::wire::remote_pairing::{Notice, OpenReply, WriteReply};
        let open = Write::Open {
            target: "vm".into(),
            device: "app".into(),
            class: Class::App,
        };
        let names = ("Test VM", Some("mac-garden"));
        let opened = |answer| {
            let mut state = RemotePairing::default();
            assert!(state.begin_write(open.clone()));
            if let Some(answer) = answer {
                state.attempt_id = state.finish_write(Op::CallosumRemotePairingOpen, answer);
            }
            state
        };
        assert_eq!(confirming_failed(&opened(None), names), None);
        assert_eq!(
            confirming_failed(&opened(Some(Err(Failure::OutcomeUnknown))), names),
            None
        );
        assert_eq!(
            confirming_failed(
                &opened(Some(Err(Failure::Refused(Refusal::TargetUnavailable)))),
                names
            )
            .as_deref(),
            Some("That computer isn’t connected for this right now.")
        );
        let mut state = opened(Some(Ok(WriteReply::Opened(OpenReply {
            attempt_id: "a1".into(),
        }))));
        assert_eq!(confirming_failed(&state, names), None);
        let notice = |state, attempt: &str| Notice {
            state,
            attempt_id: Some(attempt.into()),
            reason: Some("fed_not_allowed".into()),
            retry_after_s: None,
        };
        let generation = state.begin_watch(None);
        state.apply_notice(generation, Some("a1"), notice(State::Connecting, "a1"));
        assert_eq!(confirming_failed(&state, names), None);
        assert!(!not_allowed(&state));
        state.apply_notice(generation, Some("a1"), notice(State::Failed, "a1"));
        assert!(not_allowed(&state));
        let words = confirming_failed(&state, names).unwrap();
        assert!(
            words.contains("run `ck callosum remote-pair allow mac-garden --classes app` there"),
            "{words}"
        );
    }

    /// When the confirming computer lost the target before it reported, the
    /// attempt ends as unknown, never as failed, and offers a fresh check.
    #[test]
    fn an_unknown_result_ends_the_attempt_and_offers_a_check() {
        use crate::wire::remote_pairing::{Notice, OpenReply, WriteReply};
        let mut state = RemotePairing::default();
        assert!(state.begin_write(Write::Open {
            target: "vm".into(),
            device: "phone".into(),
            class: Class::Phone,
        }));
        state.attempt_id = state.finish_write(
            Op::CallosumRemotePairingOpen,
            Ok(WriteReply::Opened(OpenReply {
                attempt_id: "a1".into(),
            })),
        );
        let generation = state.begin_watch(None);
        state.apply_notice(
            generation,
            Some("a1"),
            Notice {
                state: State::ResultUnknown,
                attempt_id: Some("a1".into()),
                reason: None,
                retry_after_s: None,
            },
        );
        assert!(ended(&state));
        assert_eq!(confirming_failed(&state, ("Test VM", None)), None);
        let parts = started(
            ("Ada\u{2019}s phone", Class::Phone),
            ("Test VM", None),
            &state,
            false,
            0,
        );
        let Part::Line(line) = &parts[0] else {
            panic!("the first part is a line")
        };
        assert_eq!(
            line.words,
            "Test VM\u{2019}s answer didn\u{2019}t arrive, so it isn\u{2019}t known whether Ada\u{2019}s \
             phone was added."
        );
        let Part::Buttons(buttons) = &parts[1] else {
            panic!("the second part is the buttons")
        };
        assert!(matches!(
            buttons.iter().map(|b| b.action).collect::<Vec<_>>()[..],
            [Action::Check, Action::Done]
        ));
    }
}
