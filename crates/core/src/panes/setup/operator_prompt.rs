//! Rules for offering to set up this computer's own check that it can ask
//! whether it's the person, from a place where a refusal said this computer
//! couldn't ask. The offer runs only `ck setup operator-prompt --stream` in
//! the setup sheet; nothing presses the refused control again by itself.

use std::borrow::Cow;

use crate::setup::PartState;
use crate::setup::inputs::Entry;
use crate::setup::state::{Part, SetupState};
use crate::wire::projects::{PRESENCE_UNAVAILABLE, cannot_ask_words, presence_words};
use crate::wire::settings::lifecycle::{OperatorPrompt, OperatorPromptState, RULE_OUTDATED};

use super::{Act, Foot, StartFailure, Step, Weight};

/// The words on the one button under a qualifying refusal.
pub const BUTTON: &str = "Set up\u{2026}";
/// What follows a specific first sentence when the button stands, in place
/// of the service's advice naming a terminal command.
pub const CANT_CHECK_YET: &str = "This computer can\u{2019}t check that it\u{2019}s you yet.";
/// The whole sentence for a confirmation service refusal of reason
/// `setup_required` when the button stands: it refused before anything was
/// done, so nothing changed.
pub const CANT_CHECK_NOT_CHANGED: &str =
    "This computer can\u{2019}t check that it\u{2019}s you yet, so nothing was changed.";
/// The sheet's title for a run of that one part.
pub const SHEET_TITLE: &str = "Let this computer ask you";
/// The step's heading once that one part ended `done`.
pub const DONE_TITLE: &str = "This computer can ask you now.";
/// The button that closes the sheet on that `done` page.
pub const DONE_BUTTON: &str = "Done";
/// What the `TooOld` page tells the person to run in a terminal for this part.
pub const TOO_OLD_COMMAND: &str = "ck setup operator-prompt";

/// `part.reason` when this account is no administrator and an administrator
/// has to allow this part.
pub const NEEDS_ADMINISTRATOR: &str = "needs_administrator";
/// Label of the button that copies that administrator's command.
pub const COPY: &str = "Copy";
/// Label of that button after a press put the command on the clipboard.
pub const COPIED: &str = "Copied";

/// The command to show and copy for a `needs_administrator` `limited` part,
/// or none when `ck` sent none (then the page shows the sentence alone).
pub fn needs_admin_command(part: &Part) -> Option<&str> {
    if part.reason.as_deref() != Some(NEEDS_ADMINISTRATOR) {
        return None;
    }
    part.command.as_deref().filter(|c| !c.trim().is_empty())
}

/// Whether this computer's service can run that one part from Alfonso now:
/// `server.describe` listed its setup capability, and `operator_prompt` says
/// `setup_required`.
///
/// `rule_outdated` is reported only when nobody has a graphical session on
/// this computer, and says this computer can already ask at its own screen;
/// it keeps today's words and gets no button. A computer whose Alfonso
/// window is open has a screen, so `rule_missing` needs no further check.
pub fn service_offers(prompt: Option<&OperatorPrompt>, capability: bool) -> bool {
    capability
        && prompt.is_some_and(|prompt| {
            prompt.state == OperatorPromptState::SetupRequired
                && prompt.reason.as_deref() != Some(RULE_OUTDATED)
        })
}

/// The words and button for a local refusal that couldn't ask the person
/// (`projects::cannot_ask`), whose own sentence before the service's advice
/// was `first`. `offer_button` must already be false for a refusal from
/// another computer. When the button does not stand, today's words stay.
pub fn cannot_ask_line<'a>(
    first: &'a str,
    prompt: Option<&OperatorPrompt>,
    offer_button: bool,
) -> (Cow<'a, str>, bool) {
    if !offer_button {
        return (cannot_ask_words(first, prompt), false);
    }
    let general = presence_words(PRESENCE_UNAVAILABLE).unwrap_or(first);
    if first == general {
        (Cow::Borrowed(first), true)
    } else {
        (format!("{first} {CANT_CHECK_YET}").into(), true)
    }
}

/// The words and button for a local Callosum `operator_confirmation`
/// refusal: `setup_required` is true only when its `detail.reason` is
/// `setup_required`. Callosum's message mixes its advice and command into
/// one sentence, so with the button the whole sentence is replaced.
/// Without the button (or without `setup_required`) today's words stay.
pub fn confirmation_setup_line<'a>(
    sentence: &'a str,
    setup_required: bool,
    offer_button: bool,
) -> (Cow<'a, str>, bool) {
    if setup_required && offer_button {
        (Cow::Borrowed(CANT_CHECK_NOT_CHANGED), true)
    } else {
        (Cow::Borrowed(sentence), false)
    }
}

/// The step a sheet shows for `entry`. Only a run of `Entry::OperatorPrompt`
/// has the one-part endings; other entries keep setup's usual steps.
pub fn step_for<'a>(
    entry: Entry,
    state: &'a SetupState,
    failure: Option<StartFailure<'a>>,
) -> Step<'a> {
    let base = super::step(state, failure);
    if entry != Entry::OperatorPrompt || !matches!(base, Step::Done) {
        return base;
    }
    match state.parts.first() {
        Some(part) if part.state == Some(PartState::Done) => Step::OperatorPromptDone(part),
        Some(part) => Step::OperatorPromptLimited(part),
        None => base,
    }
}

/// The foot for `entry`'s step. A one-part run's failure pages offer Try
/// again, which starts that same entry again, even when setup's error says
/// `retry` is false — except `macos_too_old`, where this Mac's macOS is older
/// than CortexKit supports and starting setup again can't help: there only
/// Close stands, as on every other setup. Setup's `Unfinished` foot is
/// already the log button (when known) beside a primary Try again, with
/// Escape closing.
pub fn foot_for(entry: Entry, step: &Step<'_>, words_ready: bool, log: bool) -> Foot {
    let offers_retry = match step {
        Step::Refused(error) => error.code.as_deref() != Some(crate::setup::MACOS_TOO_OLD),
        Step::NoResult => true,
        _ => false,
    };
    if entry == Entry::OperatorPrompt && offers_retry {
        return super::foot(&Step::Unfinished, words_ready, log);
    }
    let mut foot = super::foot(step, words_ready, log);
    if entry == Entry::OperatorPrompt
        && let Step::OperatorPromptLimited(part) = step
        && needs_admin_command(part).is_some()
    {
        foot.buttons
            .insert(0, super::button(COPY, Act::CopyCommand, Weight::Plain));
    }
    foot
}

/// The command the `TooOld` page names for `entry`: the one this entry needs
/// rather than plain `ck setup`.
pub fn too_old_command(entry: Entry) -> &'static str {
    if entry == Entry::OperatorPrompt {
        TOO_OLD_COMMAND
    } else {
        super::TOO_OLD_COMMAND
    }
}
