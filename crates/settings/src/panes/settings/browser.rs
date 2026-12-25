//! The status line under Browser and Computer Use's Fonso browser setting:
//! what the module says of Google Chrome on this computer (`browser.detect`,
//! [`crate::wire::browser_detect`]), weighed against the setting the row
//! shows.
//!
//! The module answers from the settings it runs with, and a changed setting
//! applies only once the module restarts. So an answer of `off` under a
//! setting of Automatic says the change waits for a restart, as does any
//! other answer under a setting of Off. The page reads once when it is
//! shown and again only when the person presses Check again; it never
//! polls.

use serde_json::Value;

use crate::wire::browser_detect::Status;

/// The module whose page shows the line.
pub const MODULE: &str = crate::wire::browser_detect::MODULE_ID;

/// The Fonso browser setting, whose row shows the line.
pub const MODE: &str = "/browser/mode";

pub const FOUND: &str = "Google Chrome is ready on this computer.";
pub const MISSING: &str = "Google Chrome isn’t on this computer. Install it, then check again.";
pub const UNVERIFIED: &str = "Couldn’t verify Google Chrome on this computer. Check the Chrome installation, then check again.";
pub const TURNS_ON: &str = "Turns on after Browser and Computer Use restarts.";
pub const TURNS_OFF: &str =
    "Turns off after Browser and Computer Use restarts. Until then, Fonsos can still use Chrome.";
pub const UNSUPPORTED: &str =
    "This version of Browser and Computer Use has no Fonso browser on this computer.";
pub const FAILED: &str =
    "Couldn’t check for Google Chrome: Browser and Computer Use isn’t running right now.";

/// The button that reads again, and its words while that read is out.
pub const CHECK_AGAIN: &str = "Check again";
pub const CHECKING: &str = "Checking…";

/// The Fonso browser setting as its row shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Automatic,
    Off,
}

impl Mode {
    /// The setting's value as the row shows it. None for no value or one
    /// the schema doesn't list, from which the line can't tell whether a
    /// restart is due.
    pub fn of(value: Option<&Value>) -> Option<Self> {
        match value?.as_str()? {
            "automatic" => Some(Self::Automatic),
            "off" => Some(Self::Off),
            _ => None,
        }
    }
}

/// The answer to the last read, while the page holds one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Found(Status),
    /// No answer came: the module isn't running, or refused, or answered
    /// something unreadable. Nothing earlier stands in for it.
    Failed,
}

/// How the line's mark looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Success,
    Warning,
    Info,
    Danger,
}

/// The line under the setting's description.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub tone: Tone,
    pub words: &'static str,
    /// Whether Check again goes with it: only where reading again could
    /// change what it says without a restart.
    pub check_again: bool,
}

/// The line for the setting `mode` and the read's `answer`. None before a
/// read has answered, for an answer the page can't place, and when both say
/// Off.
pub fn line(mode: Option<Mode>, answer: Option<Answer>) -> Option<Line> {
    let said = |tone, words, check_again| {
        Some(Line {
            tone,
            words,
            check_again,
        })
    };
    let status = match answer? {
        Answer::Failed => return said(Tone::Danger, FAILED, true),
        Answer::Found(status) => status,
    };
    match (mode?, status) {
        (_, Status::Unknown) | (Mode::Off, Status::Off) => None,
        (Mode::Off, _) => said(Tone::Info, TURNS_OFF, false),
        (Mode::Automatic, Status::Off) => said(Tone::Info, TURNS_ON, false),
        (Mode::Automatic, Status::Detected) => said(Tone::Success, FOUND, false),
        (Mode::Automatic, Status::NotInstalled) => said(Tone::Warning, MISSING, true),
        (Mode::Automatic, Status::Unverified) => said(Tone::Warning, UNVERIFIED, true),
        (Mode::Automatic, Status::Unsupported) => said(Tone::Info, UNSUPPORTED, false),
    }
}

#[cfg(test)]
mod tests;
