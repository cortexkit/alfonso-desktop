//! The Input settings: what each key that sends from a chat's message box
//! does while an Alfonso's reply is running, and which microphone voice
//! input records from. They are saved on this computer in their own file
//! beside the appearance file, so a choice made here never reaches another
//! computer.
//!
//! Three keys send: Return, ⌘Return and ⌥Return on macOS, which are Enter,
//! Ctrl+Enter and Alt+Enter on Windows and Linux. While nothing runs each of
//! them simply sends; the setting decides what a key does to a reply that
//! is running.

use std::io;
use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};

/// One key hint: the key or keys to press, and what they do.
pub type Hint = (&'static str, &'static str);

/// The file in the app's settings folder that holds these choices.
pub const FILE: &str = "input.json";

/// What a key does while a reply is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyChoice {
    /// Adds the message to the running reply, at its next step.
    Steer,
    /// Sends the message once the running reply ends.
    Queue,
    /// Stops the running reply, then sends the message as the next turn.
    Interrupt,
    /// Return only: Return starts a new line, and Shift+Return sends as
    /// Return would otherwise steer.
    NewLine,
}

impl KeyChoice {
    /// Reads the word used in the file.
    pub fn from_word(word: &str) -> Option<Self> {
        match word {
            "steer" => Some(Self::Steer),
            "queue" => Some(Self::Queue),
            "interrupt" => Some(Self::Interrupt),
            "new_line" => Some(Self::NewLine),
            _ => None,
        }
    }

    /// The name the settings page and the status bar give the choice.
    pub fn name(self) -> &'static str {
        match self {
            Self::Steer => "Steer",
            Self::Queue => "Queue",
            Self::Interrupt => "Interrupt",
            Self::NewLine => "New line",
        }
    }

    /// The line under the choice's name in its menu.
    pub fn about(self, mac: bool) -> &'static str {
        match self {
            Self::Steer => "Adds it to the reply that is running, at its next step.",
            Self::Queue => "Sends it when the reply ends.",
            Self::Interrupt => "Stops the reply, then sends it.",
            Self::NewLine if mac => {
                "Starts a new line. Shift+Return sends instead; the other two keys still send."
            }
            Self::NewLine => {
                "Starts a new line. Shift+Enter sends instead; the other two keys still send."
            }
        }
    }
}

/// The name printed on the key that sends or presses: Return on a Mac's
/// keyboard, Enter on every other.
pub const RETURN: &str = return_name(cfg!(target_os = "macos"));

const fn return_name(mac: bool) -> &'static str {
    if mac { "Return" } else { "Enter" }
}

/// The name of a key to show, such as "Shift+Return", with Return or Enter
/// in it replaced by the one this system's keyboards print. The app's lists
/// of keys hold either name.
pub fn key_name(key: &str) -> String {
    key_name_on(key, cfg!(target_os = "macos"))
}

fn key_name_on(key: &str, mac: bool) -> String {
    key.replace(return_name(!mac), return_name(mac))
}

/// One of the three keys that send from the message box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendKey {
    /// Return (Enter off macOS).
    Return,
    /// ⌘Return (Ctrl+Enter off macOS).
    Command,
    /// ⌥Return (Alt+Enter off macOS).
    Option,
}

impl SendKey {
    /// The keys in the order the settings page and the status bar name them.
    pub const ALL: [SendKey; 3] = [SendKey::Return, SendKey::Command, SendKey::Option];

    /// The key as the settings page and the status bar write it: with ⌘ and
    /// ⌥ on macOS, and with Ctrl+ and Alt+ elsewhere.
    pub fn label(self, mac: bool) -> &'static str {
        match (self, mac) {
            (Self::Return, true) => "Return",
            (Self::Command, true) => "\u{2318}Return",
            (Self::Option, true) => "\u{2325}Return",
            (Self::Return, false) => "Enter",
            (Self::Command, false) => "Ctrl+Enter",
            (Self::Option, false) => "Alt+Enter",
        }
    }

    /// The choices this key offers. Only Return can start a new line: the
    /// other two keys always send.
    pub fn choices(self) -> &'static [KeyChoice] {
        match self {
            Self::Return => &[
                KeyChoice::Steer,
                KeyChoice::Queue,
                KeyChoice::Interrupt,
                KeyChoice::NewLine,
            ],
            Self::Command | Self::Option => {
                &[KeyChoice::Steer, KeyChoice::Queue, KeyChoice::Interrupt]
            }
        }
    }

    /// The line under the key's name on the settings page.
    pub fn about(self, mac: bool) -> &'static str {
        match (self, mac) {
            (Self::Return, true) => {
                "What Return does while a reply is running. When nothing runs, it sends."
            }
            (Self::Command, true) => "What \u{2318}Return does while a reply is running.",
            (Self::Option, true) => "What \u{2325}Return does while a reply is running.",
            (Self::Return, false) => {
                "What Enter does while a reply is running. When nothing runs, it sends."
            }
            (Self::Command, false) => "What Ctrl+Enter does while a reply is running.",
            (Self::Option, false) => "What Alt+Enter does while a reply is running.",
        }
    }

    /// What the message box says for a moment after this key, set to
    /// Interrupt, was let go before its hold ran its course.
    pub fn interrupt_hint(self, mac: bool) -> &'static str {
        match (self, mac) {
            (Self::Return, true) => "Hold Return to interrupt",
            (Self::Command, true) => "Hold \u{2318}Return to interrupt",
            (Self::Option, true) => "Hold \u{2325}Return to interrupt",
            (Self::Return, false) => "Hold Enter to interrupt",
            (Self::Command, false) => "Hold Ctrl+Enter to interrupt",
            (Self::Option, false) => "Hold Alt+Enter to interrupt",
        }
    }
}

/// Shift+Return as the status bar writes it, the key that sends while
/// Return starts a new line.
pub fn shift_return(mac: bool) -> &'static str {
    if mac { "\u{21e7}Return" } else { "Shift+Enter" }
}

/// What each sending key does while a reply runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    pub plain: KeyChoice,
    pub command: KeyChoice,
    pub option: KeyChoice,
}

impl Default for Keys {
    fn default() -> Self {
        Input::default().keys()
    }
}

impl Keys {
    /// What `key` is set to.
    pub fn of(self, key: SendKey) -> KeyChoice {
        match key {
            SendKey::Return => self.plain,
            SendKey::Command => self.command,
            SendKey::Option => self.option,
        }
    }
}

/// The person's Input choices. Each one the file lacks, or holds in a word
/// this app doesn't know, takes its default on its own, so one unreadable
/// choice never resets the others; a member this app doesn't know is
/// skipped.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Input {
    /// Return steers by default: it is what Return did before it could be
    /// set.
    #[serde(
        rename = "return",
        default = "steer",
        deserialize_with = "saved_return"
    )]
    pub plain: KeyChoice,
    /// ⌘Return queues by default: it is what ⌘Return did before it could
    /// be set. Ctrl+Enter off macOS.
    #[serde(default = "queue", deserialize_with = "saved_command")]
    pub command_return: KeyChoice,
    /// ⌥Return interrupts by default, so each of the three keys does
    /// something different out of the box. Alt+Enter off macOS.
    #[serde(default = "interrupt", deserialize_with = "saved_option")]
    pub option_return: KeyChoice,
    /// The input device voice input records from, by the name the system
    /// gives it. None, the default, follows the system's own default
    /// input, so a computer with one microphone needs no choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub microphone: Option<String>,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            plain: KeyChoice::Steer,
            command_return: KeyChoice::Queue,
            option_return: KeyChoice::Interrupt,
            microphone: None,
        }
    }
}

fn steer() -> KeyChoice {
    KeyChoice::Steer
}

fn queue() -> KeyChoice {
    KeyChoice::Queue
}

fn interrupt() -> KeyChoice {
    KeyChoice::Interrupt
}

/// A saved choice for `key`, or its default when the word is unknown or a
/// choice that key doesn't offer, so a file written by a newer app, or
/// edited by hand, still opens.
fn saved<'de, D: Deserializer<'de>>(decoder: D, key: SendKey) -> Result<KeyChoice, D::Error> {
    let word = String::deserialize(decoder)?;
    let default = Input::default().keys().of(key);
    Ok(KeyChoice::from_word(&word)
        .filter(|choice| key.choices().contains(choice))
        .unwrap_or_else(|| {
            crate::log_line!(
                "input: {word:?} is not a choice for {}; using {}",
                key.label(true),
                default.name()
            );
            default
        }))
}

fn saved_return<'de, D: Deserializer<'de>>(decoder: D) -> Result<KeyChoice, D::Error> {
    saved(decoder, SendKey::Return)
}

fn saved_command<'de, D: Deserializer<'de>>(decoder: D) -> Result<KeyChoice, D::Error> {
    saved(decoder, SendKey::Command)
}

fn saved_option<'de, D: Deserializer<'de>>(decoder: D) -> Result<KeyChoice, D::Error> {
    saved(decoder, SendKey::Option)
}

impl Input {
    /// Reads the choices from their file. A missing or unreadable file
    /// gives the defaults.
    pub fn read(path: &Path) -> Self {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                crate::log_line!("could not read {}: {error}", path.display());
                Self::default()
            }),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    crate::log_line!("could not open {}: {error}", path.display());
                }
                Self::default()
            }
        }
    }

    pub fn keys(&self) -> Keys {
        Keys {
            plain: self.plain,
            command: self.command_return,
            option: self.option_return,
        }
    }

    /// The same choices with `key` set to `choice`, when `key` offers it.
    pub fn with(&self, key: SendKey, choice: KeyChoice) -> Self {
        let mut next = self.clone();
        if key.choices().contains(&choice) {
            match key {
                SendKey::Return => next.plain = choice,
                SendKey::Command => next.command_return = choice,
                SendKey::Option => next.option_return = choice,
            }
        }
        next
    }
}

/// The settings page's words for the Input section.
pub const TITLE: &str = "Input";
pub const CAPTION: &str = "How the message box sends while a Fonso is replying, and the microphone for voice input. Saved on this computer.";
pub const MICROPHONE_LABEL: &str = "Microphone";
pub const MICROPHONE_ABOUT: &str = "Used for voice input in the message box.";
/// The microphone choice that follows the system's default input.
pub const SYSTEM_DEFAULT: &str = "System default";

/// What the status bar says of a key set to Interrupt in a chat whose
/// running reply this app may not stop: the key queues instead.
pub const QUEUES_INSTEAD: &str = "Queues: this chat can\u{2019}t be interrupted";

/// What a press of a sending key does in the message box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// Sends the message. With `steer` it joins the running turn at its
    /// next step; without, it waits for that turn to end. Either starts a
    /// turn when none runs.
    Send { steer: bool },
    /// Starts the hold that stops the running reply and then sends the
    /// message as the next turn.
    HoldToInterrupt,
    /// Puts a new line in the message.
    NewLine,
}

/// What a key set to `choice` does when pressed. `interruptible` is
/// whether the chat has a running reply this app may stop: without one,
/// Interrupt has nothing to stop and queues, which also starts a turn when
/// none runs.
pub fn does(choice: KeyChoice, interruptible: bool) -> Does {
    match choice {
        KeyChoice::Steer => Does::Send { steer: true },
        KeyChoice::Queue => Does::Send { steer: false },
        KeyChoice::Interrupt if interruptible => Does::HoldToInterrupt,
        KeyChoice::Interrupt => Does::Send { steer: false },
        KeyChoice::NewLine => Does::NewLine,
    }
}

/// What Shift+Return does when Return is set to `plain`: it sends and
/// steers while Return starts new lines, and otherwise starts a new line,
/// as in any text field.
pub fn shift_return_does(plain: KeyChoice) -> Does {
    if plain == KeyChoice::NewLine {
        Does::Send { steer: true }
    } else {
        Does::NewLine
    }
}

/// The status bar's hints for the sending keys while the person types in
/// the message box. While a reply runs (`running`) each key is named by
/// its setting; a key set to Interrupt in a chat whose reply this app may
/// not stop (`interruptible`) says it queues instead. While nothing runs
/// every key simply sends, so only the key that sends without a modifier
/// is named.
pub fn send_hints(mac: bool, keys: Keys, running: bool, interruptible: bool) -> Vec<Hint> {
    let plain = SendKey::Return.label(mac);
    let shift = shift_return(mac);
    if !running {
        return if keys.plain == KeyChoice::NewLine {
            vec![(shift, "Send"), (plain, KeyChoice::NewLine.name())]
        } else {
            vec![(plain, "Send")]
        };
    }
    let mut hints = Vec::new();
    for key in SendKey::ALL {
        let choice = keys.of(key);
        let words = match choice {
            KeyChoice::Interrupt if !interruptible => QUEUES_INSTEAD,
            choice => choice.name(),
        };
        hints.push((key.label(mac), words));
        if choice == KeyChoice::NewLine {
            hints.push((shift, KeyChoice::Steer.name()));
        }
    }
    hints
}

/// The key that does `choice` while a reply runs, as the settings page
/// writes it: Shift+Return for Steer while Return starts new lines, else
/// the first of Return, ⌘Return and ⌥Return set to it. None when no key
/// does.
pub fn key_for(mac: bool, keys: Keys, choice: KeyChoice) -> Option<&'static str> {
    if choice == KeyChoice::Steer && keys.plain == KeyChoice::NewLine {
        return Some(shift_return(mac));
    }
    SendKey::ALL
        .into_iter()
        .find(|key| keys.of(*key) == choice)
        .map(|key| key.label(mac))
}

/// What Send says of itself when pointed at, while a reply runs and the
/// message would join it: naming the key that steers, if one does.
pub fn steer_help(mac: bool, keys: Keys) -> String {
    let words = "Adds this to the turn running now, at its next step";
    key_for(mac, keys, KeyChoice::Steer)
        .map_or_else(|| words.into(), |key| format!("{words} · {key}"))
}

/// What the clock beside Send says of itself when pointed at: naming the
/// key that queues, if one does.
pub fn queue_help(mac: bool, keys: Keys) -> String {
    let words = "Sends this after the turn running now ends";
    key_for(mac, keys, KeyChoice::Queue)
        .map_or_else(|| words.into(), |key| format!("{words} · {key}"))
}

/// What Send says of itself when pointed at while nothing runs: which key
/// sends and which starts a new line.
pub fn send_help(mac: bool, keys: Keys) -> String {
    let (plain, shift) = (SendKey::Return.label(mac), shift_return(mac));
    if keys.plain == KeyChoice::NewLine {
        format!("Send · {shift}. {plain} starts a new line.")
    } else {
        format!("Send · {plain}. {shift} starts a new line.")
    }
}

#[cfg(test)]
mod tests;
