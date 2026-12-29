//! Keyboard rules for the chat's ordered stops. The pane supplies names and
//! visibility, then carries out the requested press, scroll or other action.

use crate::{
    chat_levels::Level,
    pane_keys::{Hint, RUNE_CHAT},
    panes::opens::Opens,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop<Id> {
    pub id: Id,
    pub kind: Kind<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind<Id> {
    Message,
    Stretch {
        open: bool,
    },
    /// A parent names a stretch line only when the line is drawn.
    Call {
        parent: Option<Id>,
    },
    Thinking {
        parent: Option<Id>,
        whole: bool,
    },
    Arrival(Arrival),
    Ask,
    AskReply,
    /// The card of a voice call that ended.
    VoiceCall,
    Changes,
    File,
    Picture,
    Link,
    Report {
        whole: bool,
    },
    Status(Status),
    Working,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrival {
    Conversation,
    RoomPost,
    Worker,
    Command,
    Ask,
    Approval,
    Notice,
}

impl From<&Opens> for Arrival {
    fn from(opens: &Opens) -> Self {
        match opens {
            Opens::Conversation { .. } | Opens::Sent { .. } => Self::Conversation,
            Opens::Room { .. } => Self::RoomPost,
            Opens::Work { .. } | Opens::Sidekick { .. } => Self::Worker,
            Opens::Command { .. } => Self::Command,
            Opens::Ask { .. } => Self::Ask,
            Opens::Approval { .. } => Self::Approval,
            Opens::Words => Self::Notice,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    CallDoctor,
    InstallProgram,
    ProgramSettings,
    ChooseModel,
    TryAgain,
    SendNow,
    Edit,
    Delete,
    Discard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter { repeat: bool, stop_offered: bool },
    Escape,
    Level(Level),
    Quote,
    Copy { selected: bool },
    SendNow,
    Settings,
    Model,
    Scroll(Scroll),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    PageUp,
    PageDown,
    Home,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    /// Bring the new ring into view, or reveal its existing stop before acting.
    Reveal,
    /// Activate the ringed stop using its pointer action.
    Press,
    StartStopHold,
    Write,
    QuoteSelection,
    QuoteMessage,
    CopySelection,
    CopyMessage,
    SendNow,
    Settings,
    Model,
    Level(Level),
    Scroll(Scroll),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step<Id> {
    pub ring: Option<Id>,
    pub action: Action,
}

impl<Id> Kind<Id> {
    fn parent(&self) -> Option<&Id> {
        match self {
            Self::Call { parent } | Self::Thinking { parent, .. } => parent.as_ref(),
            _ => None,
        }
    }

    fn enter_hint(&self) -> Hint {
        let words = match self {
            Self::Working => return ("Hold Enter", "Stop"),
            Self::Message => "Write",
            Self::Stretch { open: false } => "Open the stretch",
            Self::Stretch { open: true } => "Shut the stretch",
            Self::Call { .. } => "Open the call",
            Self::Thinking { whole: false, .. } => "Show it whole",
            Self::Thinking { whole: true, .. } => "Fold the thinking",
            Self::Arrival(arrival) => match arrival {
                Arrival::Conversation => "Open the conversation",
                Arrival::RoomPost => "Read the room post",
                Arrival::Worker => "Open the worker’s window",
                Arrival::Command => "Read the command report",
                Arrival::Ask => "Open the ask",
                Arrival::Approval => "Open the approval",
                Arrival::Notice => "Read the notice",
            },
            Self::Ask => "Open the ask",
            Self::AskReply => "Open the reply",
            Self::VoiceCall => "Open the conversation",
            Self::Changes => "Open the changes",
            Self::File => "Open the file",
            Self::Picture => "Open the picture",
            Self::Link => "Open the link",
            Self::Report { whole: false } => "Show what it said",
            Self::Report { whole: true } => "Hide what it said",
            Self::Status(status) => match status {
                Status::TryAgain => crate::wire::outbox::Choice::TryAgain.label(),
                Status::SendNow => "Send now",
                Status::CallDoctor => crate::commands::CALL_DOCTOR,
                Status::InstallProgram => "Install the program",
                Status::ProgramSettings => super::harness_install::OPEN_SETTINGS,
                Status::ChooseModel => crate::wire::outbox::Choice::ChooseModel.label(),
                Status::Edit => "Edit",
                Status::Delete => "Delete",
                Status::Discard => "Discard",
            },
        };
        ("Enter", words)
    }
}

/// A stop is in sight when any part of it intersects the viewport. Up and
/// Down can re-anchor an offscreen ring; keys that act on it only reveal it.
pub fn step<Id: Clone + Eq>(
    stops: &[Stop<Id>],
    ring: Option<&Id>,
    in_sight: impl Fn(&Id) -> bool,
    key: Key,
) -> Step<Id> {
    let index = ring.and_then(|id| stops.iter().position(|stop| &stop.id == id));
    let current = index.map(|i| &stops[i]);
    let visible = current.is_some_and(|stop| in_sight(&stop.id));
    let on_message = current.is_some_and(|stop| matches!(stop.kind, Kind::Message));
    let keep = |action| Step {
        ring: current.map(|stop| stop.id.clone()),
        action,
    };
    let move_to = |next: Option<&Stop<Id>>| Step {
        ring: next.map(|stop| stop.id.clone()),
        action: if next.is_some() {
            Action::Reveal
        } else {
            Action::None
        },
    };
    let act_on_ring = |action| keep(if visible { action } else { Action::Reveal });
    match key {
        Key::Up | Key::Down if current.is_some() && !visible => {
            let next = if key == Key::Up {
                stops.iter().rfind(|stop| in_sight(&stop.id))
            } else {
                stops.iter().find(|stop| in_sight(&stop.id))
            };
            next.map_or_else(|| keep(Action::None), |stop| move_to(Some(stop)))
        }
        Key::Up => match index {
            Some(0) => keep(Action::None),
            Some(i) => move_to(stops.get(i - 1)),
            None => move_to(stops.last()),
        },
        Key::Down => move_to(index.and_then(|i| stops.get(i + 1))),
        Key::Left | Key::Right | Key::Enter { .. } if current.is_some() && !visible => {
            keep(Action::Reveal)
        }
        Key::Left => match current.map(|stop| &stop.kind) {
            Some(Kind::Stretch { open: true }) => keep(Action::Press),
            Some(kind) => kind
                .parent()
                .and_then(|id| stops.iter().find(|stop| &stop.id == id))
                .map_or_else(|| keep(Action::None), |stop| move_to(Some(stop))),
            None => keep(Action::None),
        },
        Key::Right => match current.map(|stop| &stop.kind) {
            Some(Kind::Stretch { open: false }) => keep(Action::Press),
            _ => keep(Action::None),
        },
        Key::Enter {
            repeat,
            stop_offered,
        } => match current.map(|stop| &stop.kind) {
            None | Some(Kind::Message) => keep(Action::Write),
            Some(Kind::Working) if repeat || !stop_offered => keep(Action::None),
            Some(Kind::Working) => keep(Action::StartStopHold),
            Some(_) => keep(Action::Press),
        },
        Key::Escape => move_to(None),
        Key::Level(level) => keep(Action::Level(level)),
        Key::Quote if on_message => act_on_ring(Action::QuoteMessage),
        Key::Quote => keep(Action::QuoteSelection),
        Key::Copy { selected: false } if on_message => act_on_ring(Action::CopyMessage),
        Key::Copy { .. } => keep(Action::CopySelection),
        Key::SendNow => keep(Action::SendNow),
        Key::Settings => keep(Action::Settings),
        Key::Model => keep(Action::Model),
        Key::Scroll(Scroll::End) => Step {
            ring: None,
            action: Action::Scroll(Scroll::End),
        },
        Key::Scroll(scroll) => keep(Action::Scroll(scroll)),
    }
}

/// Keep a surviving ring by identity. A closing stretch keeps its ring on its
/// line; otherwise a vanished stop hands it to the nearest surviving stop before it.
pub fn replacement<'a, Id: Eq>(
    before: &[Stop<Id>],
    after: &'a [Stop<Id>],
    ring: &Id,
) -> Option<&'a Id> {
    let find = |id| {
        after
            .iter()
            .find(|stop| &stop.id == id)
            .map(|stop| &stop.id)
    };
    find(ring).or_else(|| {
        let index = before.iter().position(|stop| &stop.id == ring)?;
        before[index]
            .kind
            .parent()
            .and_then(|parent| {
                after
                    .iter()
                    .find(|stop| {
                        &stop.id == parent && matches!(stop.kind, Kind::Stretch { open: false })
                    })
                    .map(|stop| &stop.id)
            })
            .or_else(|| before[..index].iter().rev().find_map(|stop| find(&stop.id)))
    })
}

const COPY: &str = if cfg!(target_os = "macos") {
    "⌘C"
} else {
    "Ctrl+C"
};

/// Start with the action (Write at rest), then what applies only at this stop.
pub fn hints<Id>(kind: Option<&Kind<Id>>, model: bool, stop_offered: bool) -> Vec<Hint> {
    let mut hints = Vec::new();
    if !matches!(kind, Some(Kind::Working)) || stop_offered {
        hints.push(kind.map_or(RUNE_CHAT[0], Kind::enter_hint));
    }
    match kind {
        Some(Kind::Message) => hints.extend([("q", "Quote it"), (COPY, "Copy it")]),
        Some(Kind::Stretch { open: true }) => hints.push(("←", "Shut the stretch")),
        Some(kind) if kind.parent().is_some() => hints.push(("←", "Back to the stretch")),
        _ => {}
    }
    hints.push(RUNE_CHAT[1]);
    if kind.is_some() {
        hints.push(("Esc", "Let go"));
    }
    for &(key, words) in &RUNE_CHAT[2..] {
        if (model || key != "m") && !hints.iter().any(|&(shown, _)| shown == key) {
            hints.push((key, words));
        }
    }
    hints
}

/// A key pressed while the platform's shortcut key is held: ⌘ on macOS,
/// Ctrl elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chord {
    /// A key that types a character, as the system names it with the
    /// shortcut key held.
    Char(char),
    Return,
}

/// The chat's commands on the platform's shortcut key. Unlike the letters
/// m, d, q and s, which type while the message box has the keyboard, these
/// work there as well as in the chat itself. On macOS ⌘M minimizes the
/// window and ⌘Q quits, so Model adds Shift and Quote takes the ' key, as
/// Apple Mail's quote key does. Send now adds Shift to ⌘Return, which sends
/// after the turn.
///
/// `shift` says whether Shift is held. `base` is the character the key
/// types on the person's keyboard layout with no modifiers, when the system
/// says. Quote follows the key that carries the ' mark: on a layout where '
/// needs Shift, the chord arrives with Shift and the ' itself, and where
/// the system names another character under the shortcut key, the layout's
/// own ' key still counts.
pub fn command(chord: Chord, shift: bool, base: Option<char>) -> Option<Key> {
    match chord {
        Chord::Return if shift => Some(Key::SendNow),
        Chord::Char('m' | 'M') if shift => Some(Key::Model),
        Chord::Char('d' | 'D') if !shift => Some(Key::Settings),
        Chord::Char('\'') => Some(Key::Quote),
        Chord::Char(_) if !shift && base == Some('\'') => Some(Key::Quote),
        _ => None,
    }
}

/// What decides which of the commands the status bar names while the
/// person types in the chat's message box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Typing {
    /// No runner can take a first message yet.
    pub draft_only: bool,
    /// A message waits for the running turn to end and can be sent now.
    pub send_now: bool,
    /// Quote has something to take: selected words, the ringed message or
    /// a reply.
    pub quote: bool,
    /// The chat offers its model picker.
    pub model: bool,
    /// A reply is running, so each sending key does what its Input
    /// setting says.
    pub running: bool,
    /// The running reply can be stopped from this app, so a key set to
    /// Interrupt interrupts rather than queues.
    pub interruptible: bool,
    /// What the person set each sending key to do.
    pub keys: crate::input::Keys,
}

/// The keys that work while the person types in the chat's message box, in
/// the order the status bar names them. The sending keys come first, as
/// [`crate::input::send_hints`] names them. The letters type there, so the
/// commands are named by their shortcut-key chords, written with ⌘ and ⇧
/// on macOS and Ctrl+ and Shift+ elsewhere.
pub fn typing_hints(mac: bool, typing: Typing) -> Vec<Hint> {
    let [send_now, quote, model, settings] = if mac {
        ["⌘⇧Return", "⌘'", "⌘⇧M", "⌘D"]
    } else {
        ["Ctrl+Shift+Return", "Ctrl+'", "Ctrl+Shift+M", "Ctrl+D"]
    };
    let mut hints = if typing.draft_only {
        Vec::new()
    } else {
        crate::input::send_hints(mac, typing.keys, typing.running, typing.interruptible)
    };
    if typing.send_now && !typing.draft_only {
        hints.push((send_now, "Send now"));
    }
    if typing.quote {
        hints.push((quote, "Quote"));
    }
    if typing.model {
        hints.push((model, "Model"));
    }
    hints.extend([
        (settings, "Chat settings"),
        ("/", "Commands"),
        ("@", "Name a Fonso"),
        ("Esc", "Leave the box"),
    ]);
    hints
}

#[cfg(test)]
mod tests;
