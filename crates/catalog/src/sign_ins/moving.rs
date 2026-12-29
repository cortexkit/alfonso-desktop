//! Letting another of the person's computers keep a sign-in: where it can be
//! done, which computers there are to choose from, and every sentence about
//! it. One computer keeps a sign-in and all of them use it, so when that
//! computer sleeps for days or is given away, another one has to keep it.
//!
//! The computer that keeps a sign-in may have nothing to renew: some services
//! give a sign-in that simply lasts a year. The vault's list doesn't say which
//! kind a sign-in is, so the sentences here say "keep", never "renew".

use std::borrow::Cow;

use serde::Deserialize as _;

use super::words;
use crate::panes::computer_check::verify_its_you;
use crate::wire::connectors::moving::Refusal;
use crate::wire::connectors::{Connector, Kind, RefusalCode, State};
use crate::wire::vault_cards::ConfirmationRefusal;

/// The names of the two calls, for the vault and for the input gate, whose
/// rules every write passes.
pub const MOVE_OP: &str = "admin.login_move";
pub const STOP_OP: &str = "admin.login_move_cancel";

/// The line of an open sign-in that says which computer keeps it.
pub const KEPT_ON: &str = "Kept on";
pub const THIS_COMPUTER: &str = "This computer";
/// The button at that line's end, which opens the dialog.
pub const MOVE: &str = "Move\u{2026}";
/// The button in its place while the sign-in is on its way.
pub const STOP: &str = "Stop";

pub const LEAD: &str =
    "The computer that keeps a sign-in looks after it. Your other computers go on using it.";
/// The app can't know whether the vault will ask: that depends on the safety
/// level, and only the vault knows it when it is asked.
pub const MAY_ASK: &str = concat!("This computer may ask you to ", verify_its_you!(mid), ".");
pub const HAS_TO_BE_ON: &str = "Has to be on for the move.";
/// What a screen reader calls the dialog's list.
pub const COMPUTERS: &str = "Your other computers";
pub const CANCEL: &str = "Cancel";
/// Cancel's words once the move was sent, or can't be made any more.
pub const CLOSE: &str = "Close";
/// The dialog's button while the vault makes the move.
pub const MOVING: &str = "Moving\u{2026}";

/// Whether this computer can give `row` to another one: a sign-in that it
/// keeps and that works. An API key never moves, a copy is moved from the
/// computer that keeps it, and the vault refuses one that has ended. One kept
/// on this computer alone has no copy elsewhere that could take its place.
pub fn movable(row: &Connector) -> bool {
    row.kind == Kind::Account
        && row.home_computer.is_none()
        && row.moving.is_none()
        && row.status.state == State::Ok
        && row.sync_conflict.is_none()
        && !row.this_computer_only
}

/// How one of the person's computers can be reached from this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    Connected,
    /// Not now, in the words the Computers page has for it.
    Off(String),
    /// Connected Devices says something this app doesn't know, which doesn't
    /// say that the computer is off.
    Unknown,
}

/// One of the person's other computers, as the dialog lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    /// Its `fed-computer:` member id, which the vault is told.
    pub member: String,
    pub name: String,
    /// Its operating system's name, where that is known.
    pub system: Option<String>,
    pub reach: Reach,
}

impl Computer {
    /// Whether it can be chosen: it has to be on to take the sign-in.
    pub fn can_take(&self) -> bool {
        !matches!(self.reach, Reach::Off(_))
    }

    /// The line under its name: the system, how it is connected and, when it
    /// can't be chosen, why.
    pub fn line(&self) -> String {
        let reach = match &self.reach {
            Reach::Connected => Some("Connected"),
            Reach::Off(words) => Some(words.as_str()),
            Reach::Unknown => None,
        };
        let line = [self.system.as_deref(), reach]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" \u{b7} ");
        if self.can_take() {
            return line;
        }
        let stop = if line.ends_with(['.', '\u{2026}']) {
            ""
        } else {
            "."
        };
        format!("{line}{stop} {HAS_TO_BE_ON}")
    }
}

/// Puts the computers in the order the dialog lists them: by name, so that one
/// that connects or goes doesn't change its place under the pointer.
pub fn in_order(mut computers: Vec<Computer>) -> Vec<Computer> {
    computers.sort_by_cached_key(|one| (one.name.to_lowercase(), one.member.clone()));
    computers
}

/// The computer the sign-in would go to: the one the person `picked`, or the
/// only one that can take it.
pub fn chosen<'a>(computers: &'a [Computer], picked: Option<&str>) -> Option<&'a Computer> {
    if let Some(picked) = picked {
        return computers.iter().find(|one| one.member == picked);
    }
    let mut able = computers.iter().filter(|one| one.can_take());
    able.next().filter(|_| able.next().is_none())
}

/// What the dialog shows, and with it what its button acts on: a press counts
/// only while all of this still reads as it was drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub title: String,
    /// Whose sign-in it is, where the page knows.
    pub who: Option<String>,
    /// Why the last press moved nothing.
    pub notice: Option<String>,
    pub computers: Vec<Computer>,
    /// The chosen computer's member id.
    pub to: Option<String>,
    /// The move was sent and the vault hasn't answered.
    pub under_way: bool,
    /// The sign-in can still be moved from here.
    pub open: bool,
    /// A press can go: the vault's list was read, and the vault says that it
    /// can move a sign-in. Without that the dialog stays as it is, with its
    /// button dimmed, so that nothing jumps while a connection comes back.
    pub ready: bool,
    pub button: String,
}

/// What the dialog is made of, beside the computers.
#[derive(Clone, Debug, Default)]
pub struct Stands<'a> {
    /// The sign-in as the page names it.
    pub name: &'a str,
    pub who: Option<&'a str>,
    pub picked: Option<&'a str>,
    /// The computer a sent move goes to, until the vault has answered.
    pub sent_to: Option<&'a str>,
    /// Whether the sign-in is one that can be moved ([`movable`]).
    pub movable: bool,
    /// Whether a press can go, as [`Face::ready`] says.
    pub ready: bool,
    pub notice: Option<String>,
}

impl Face {
    pub fn new(stands: Stands<'_>, computers: Vec<Computer>) -> Self {
        let under_way = stands.sent_to.is_some();
        let to = chosen(&computers, stands.sent_to.or(stands.picked));
        Self {
            title: format!("Move {} to another computer", stands.name),
            who: stands.who.map(str::to_owned),
            notice: stands.notice,
            button: match to {
                _ if under_way => MOVING.into(),
                Some(to) => format!("Move to {}", to.name),
                None => "Move".into(),
            },
            to: to.map(|one| one.member.clone()),
            computers,
            under_way,
            open: stands.movable,
            ready: stands.ready,
        }
    }

    /// The computer the button moves the sign-in to, while it can be pressed.
    pub fn target(&self) -> Option<&Computer> {
        let to = self.to.as_deref()?;
        self.computers
            .iter()
            .find(|one| one.member == to)
            .filter(|one| self.ready && self.can_pick(one))
    }

    /// Whether a press on `computer`'s row chooses it.
    pub fn can_pick(&self, computer: &Computer) -> bool {
        self.open && !self.under_way && computer.can_take()
    }
}

/// The name of a computer inside a sentence, where the app may know none.
fn mid(name: Option<&str>) -> &str {
    name.unwrap_or("another of your computers")
}

/// The same at a sentence's start.
fn start(name: Option<&str>) -> &str {
    name.unwrap_or("The other computer")
}

/// The longest name of a computer, in characters, that a row's line says
/// whole. A longer one is cut, so that it takes no room from the sign-in's own
/// name; the open row says all of it.
const ROW_NAME_MAX: usize = 28;

/// The name `name` as a row's line says it.
pub fn row_name(name: &str) -> Cow<'_, str> {
    if name.chars().count() <= ROW_NAME_MAX {
        return name.into();
    }
    let cut: String = name.chars().take(ROW_NAME_MAX).collect();
    format!("{}\u{2026}", cut.trim_end()).into()
}

/// The row's words while the vault makes the move, before it has answered.
pub fn moving_to(to: Option<&str>) -> String {
    let to = mid(to);
    // A name that was cut ends in the same mark.
    let more = if to.ends_with('\u{2026}') {
        ""
    } else {
        "\u{2026}"
    };
    format!("Moving to {to}{more}")
}

/// The row's words while the other computer hasn't answered.
pub fn on_its_way(to: Option<&str>) -> String {
    format!("On its way to {}", mid(to))
}

/// The sentence under the line of a sign-in on its way.
pub fn waits(to: Option<&str>) -> String {
    format!(
        "{} hasn\u{2019}t answered yet. The sign-in goes on working for now.",
        start(to)
    )
}

/// The same once Stop was pressed and the other computer, which may have the
/// sign-in already, still hasn't said so.
pub fn not_stopped(to: Option<&str>) -> String {
    format!(
        "It can\u{2019}t be stopped until {} answers. The sign-in goes on working for now.",
        to.unwrap_or("the other computer")
    )
}

/// The sentence under the line of a sign-in that another computer now keeps.
pub fn moved(home: Option<&str>) -> String {
    format!("Moved. {} keeps it from now on.", start(home))
}

/// The sentence under the line of a copy: there is no button for it here.
pub fn move_from(home: Option<&str>) -> String {
    format!(
        "Move it from {}.",
        home.unwrap_or("the computer that keeps it")
    )
}

/// Why the vault didn't move the sign-in, or didn't stop its move. `to` is
/// what the other computer is called, and `home` the computer that keeps the
/// sign-in by the vault's newest list, where that is another one.
pub fn refusal(refusal: &Refusal, to: Option<&str>, home: Option<&str>) -> Cow<'static, str> {
    let cannot = |why: &str| format!("{} can\u{2019}t take it: {why}.", start(to)).into();
    match refusal.code.as_str() {
        "computer_not_found" => match to {
            Some(to) => format!("{to} isn\u{2019}t one of your paired computers any more.").into(),
            None => "It isn\u{2019}t one of your paired computers any more.".into(),
        },
        "vault_update_needed" => format!(
            "Update CortexKit on {} first.",
            to.unwrap_or("the other computer")
        )
        .into(),
        "home_unreachable" => format!(
            "{} isn\u{2019}t on right now, or doesn\u{2019}t share sign-ins with this computer.",
            start(to)
        )
        .into(),
        // The check can also end without the person's answer, and then the
        // vault gives the reason.
        "approval_declined"
            if matches!(
                refusal.check,
                None | Some(ConfirmationRefusal::Declined {
                    reason: "person",
                    ..
                })
            ) =>
        {
            "You said no, so nothing changed.".into()
        }
        "needs_reauth" => "This sign-in has ended. Sign in again, then move it.".into(),
        "credential_moving" => words::ALREADY_MOVING.into(),
        "login_move_not_found" => "It isn\u{2019}t on its way any more.".into(),
        "manage_home_elsewhere" => format!("It\u{2019}s kept on {} already.", mid(home)).into(),
        "login_move_no_copy" => cannot("it doesn\u{2019}t have this sign-in yet"),
        "login_move_sharing_off" => cannot("it doesn\u{2019}t share it"),
        "credential_id_is_local" => cannot("it has a sign-in of its own with this name"),
        code => own_sentence(refusal.message.as_deref())
            .map(|message| message.to_owned().into())
            .or_else(|| {
                let check = refusal.check.as_ref()?;
                Some(crate::vault_view::confirmation_words(check, false, None).into())
            })
            .unwrap_or_else(|| {
                let known = RefusalCode::deserialize(serde_json::Value::from(code))
                    .unwrap_or(RefusalCode::Unknown);
                words::refusal(known, "The provider", None)
            }),
    }
}

/// Whether a refusal with `code` says that the list the press was made over is
/// out of date.
pub fn rereads(code: &str) -> bool {
    matches!(
        code,
        "manage_home_elsewhere" | "login_move_not_found" | "credential_moving" | "not_found"
    )
}

/// The longest sentence of the vault's that the app repeats.
const LONGEST: usize = 240;

/// The vault's own words, where they are a sentence for a person and not a
/// code or an id.
fn own_sentence(message: Option<&str>) -> Option<&str> {
    let message = message?.trim();
    let reads = message.starts_with(char::is_uppercase)
        && message.ends_with(['.', '!', '?'])
        && message.contains(' ')
        && message.chars().count() <= LONGEST
        && !message.contains(|c: char| c.is_control() || matches!(c, '_' | '{' | '}' | '`'))
        && !message.contains("fed-computer:");
    reads.then_some(message)
}

#[cfg(test)]
mod tests;
