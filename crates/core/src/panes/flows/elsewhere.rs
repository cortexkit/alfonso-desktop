//! The flows of the paired computers beside this one's.
//!
//! The page shows one mixed list: what belongs together is one group,
//! whichever computers its flows run on, and each row names its computer. A
//! computer that didn't give its flows, or not lately, gets one line under
//! the list that says why; what is missing is never drawn as nothing.
//!
//! A flow's id is only its own on its computer. So a flow is told by its
//! computer and its id together, everywhere here.

use std::borrow::Cow;

use crate::panes::ask_dialog::approval::ANOTHER_COMPUTER;
use crate::wire::conn::app_too_old;
use crate::wire::flows::{Changed, Standing, Toggle, Trouble, Unread};

use super::*;

/// Whether the page shows the flows of paired computers. Off until the
/// person who owns the app says yes: with it, whoever sits at one of
/// somebody's computers can pause and uninstall flows on all the others.
const OFFERED: bool = false;

/// [`OFFERED`], and always in tests. `sample` says the window draws the
/// sample fleet, which the pictures of these screens are made from.
pub fn offered(sample: bool) -> bool {
    OFFERED || sample || cfg!(any(test, feature = "test-support"))
}

/// The longest name of a computer, in characters, that a flow's row says
/// whole. A longer one is cut, so it takes no room from the flow's title.
const ROW_NAME_MAX: usize = 28;

/// One computer's flows, as the list and the details read them.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    /// The paired computer, by its pairing's fingerprint; none for this one.
    pub computer: Option<&'a str>,
    /// What the person calls it.
    pub name: &'a str,
    pub held: &'a Flows,
    /// How the overview shown stands. This computer's says of itself whether
    /// it was read, so it is always current.
    pub standing: Standing,
}

/// The computers whose flows a list shows, this one first and the others in
/// the order of the Computers page.
#[derive(Clone)]
pub struct Sources<'a> {
    pub list: Vec<Source<'a>>,
    /// More than one computer is paired, so every row says which one its
    /// flow runs on.
    pub named: bool,
}

impl<'a> Sources<'a> {
    /// This computer's flows alone, as on a computer paired with no other.
    pub fn here(held: &'a Flows) -> Self {
        Self {
            list: vec![Source {
                computer: None,
                name: "this computer",
                held,
                standing: Standing::Current,
            }],
            named: false,
        }
    }

    pub fn of(&self, computer: Option<&str>) -> Option<Source<'a>> {
        let mut found = self.list.iter().copied();
        found.find(|source| source.computer == computer)
    }

    /// Every overview of `scope` held now, with its computer.
    pub(super) fn read(&self, scope: &Scope) -> Vec<(Source<'a>, &'a Overview)> {
        let held = |source: &Source<'a>| match source.held.lists.get(scope) {
            Some(Ok(overview)) => Some((*source, overview)),
            _ => None,
        };
        self.list.iter().filter_map(held).collect()
    }
}

impl<'a> Source<'a> {
    /// The computer's name in a sentence about this flow: "this computer",
    /// or the paired one's own name.
    pub(super) fn place(&self) -> &'a str {
        if self.computer.is_some() {
            self.name
        } else {
            "this computer"
        }
    }

    /// Whether what a press relies on is what the computer says now.
    pub fn current(&self) -> bool {
        self.standing == Standing::Current
    }

    /// Where a flow runs, for its row and its details: "on Reef".
    pub fn on(&self) -> String {
        format!("on {}", self.name)
    }
}

/// "on Reef" as a row draws it, a long name cut.
pub fn row_place(on: &str) -> Cow<'_, str> {
    let max = ROW_NAME_MAX + "on ".len();
    if on.chars().count() <= max {
        return on.into();
    }
    let cut: String = on.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end()).into()
}

/// "On Reef", where the place stands by itself.
pub fn sentence(on: &str) -> String {
    capitalized(on)
}

/// The line under the list, and above the buttons of a picked flow, for a
/// computer whose flows aren't what it would say now; none for one whose are.
pub fn standing_line(computer: &str, standing: Standing, clock: NameClock) -> Option<String> {
    let name = &*opening(computer);
    Some(match standing {
        Standing::Current => return None,
        Standing::Reading => format!("Reading the flows on {computer}…"),
        Standing::NoAnswer { since: None } => {
            format!("{name} didn’t answer. Its flows aren’t in this list.")
        }
        Standing::NoAnswer { since: Some(at) } => format!(
            "{name} didn’t answer. Its flows are from {}.",
            since(at, clock)
        ),
        Standing::NotShared => not_shared(name),
        Standing::TooOld => too_old(computer),
        Standing::AppTooOld => app_too_old(computer),
    })
}

/// A computer's name as a sentence begins with it. The words that stand for
/// a computer without one begin with a capital there; a name the person
/// chose stays as it is.
fn opening(name: &str) -> Cow<'_, str> {
    if name == ANOTHER_COMPUTER {
        capitalized(name).into()
    } else {
        name.into()
    }
}

fn too_old(name: &str) -> String {
    format!("Update CortexKit on {name} to see its flows here.")
}

fn not_shared(name: &str) -> String {
    format!("{name} doesn’t share its flows with this computer.")
}

/// A time today as "14:05", another day's with the day before it.
fn since(at: i64, now: NameClock) -> String {
    let time = clock(at, now.zone);
    if day(at, now.zone) == day(now.now, now.zone) {
        time
    } else {
        format!("{} {time}", day(at, now.zone))
    }
}

/// Why a paired computer gave nothing of its own accord, for a part of the
/// page that has a line to itself, such as a flow's details.
pub fn trouble_words(name: &str, trouble: Trouble) -> String {
    match trouble {
        Trouble::NoAnswer => format!("{} didn’t answer.", opening(name)),
        Trouble::NotShared => not_shared(&opening(name)),
        Trouble::TooOld => too_old(name),
        Trouble::AppTooOld => app_too_old(name),
    }
}

/// Why the details of a flow on the computer `name` couldn't be read.
pub fn unread_words(name: &str, unread: Unread) -> String {
    match unread {
        Unread::Gone => GONE.into(),
        Unread::Trouble(trouble) => trouble_words(name, trouble),
    }
}

const GONE: &str = "This flow is gone.";

/// Where a flow of another computer waits for a key or a service, in place
/// of the controls that would add it here.
pub fn do_it_there(name: &str) -> String {
    format!("Do this on {name} or on your phone.")
}

/// Said when the computer can't be reached at the press.
pub fn not_reached(name: &str) -> String {
    format!("Couldn’t reach {name}. Nothing was sent.")
}

/// Said when the computer was reached again, or paired again, or named anew
/// between the draw and the press.
pub fn link_changed(name: &str) -> String {
    format!("The connection to {name} changed. Nothing was sent.")
}

/// What a flow's own change on another computer is called in a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Uninstall,
    Toggle(Toggle),
}

impl Act {
    fn verb(self) -> &'static str {
        match self {
            Self::Uninstall => "uninstall",
            Self::Toggle(Toggle::Pause) => "pause",
            Self::Toggle(Toggle::Resume) => "resume",
        }
    }
}

/// What the row says once the change `act` sent to the computer `name` ended
/// as `changed`. For a lost Uninstall, what it says if the flow turns out to
/// be there still.
pub fn changed_words(name: &str, act: Act, changed: &Changed) -> String {
    match changed {
        Changed::NotSent(Trouble::NoAnswer) => not_reached(name),
        Changed::NotSent(trouble) => {
            format!("{} Nothing was sent.", trouble_words(name, *trouble))
        }
        Changed::Refused { busy: true, .. } => crate::wire::busy_on(name),
        Changed::Refused { code, .. } if code == "not_found" => GONE.into(),
        Changed::Refused { code, .. } if code == "managed_by_core" => concat!(
            crate::module_name!(PREFRONTAL),
            " manages this flow, so it can\u{2019}t be uninstalled here."
        )
        .into(),
        Changed::Refused { .. } => {
            format!("{} refused to {} the flow.", opening(name), act.verb())
        }
        Changed::Done { .. } | Changed::Unanswered => {
            format!(
                "{} didn’t answer. The flow is still installed.",
                opening(name)
            )
        }
    }
}
