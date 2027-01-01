//! Settings' Computer permissions page: what macOS lets CortexKit's programs
//! do on this Mac and what is missing. Also the hint that leads there when a
//! Fonso needs a permission that is missing.
//!
//! Every word, state and button of both comes from here. The page never says
//! a permission is allowed unless the program itself just said so.

use subc_client_rs::{
    PermissionSetupFeature, PermissionSetupPermission, PermissionStatusRow, PermissionStatusState,
};

use crate::permission_card::Guide;
use crate::wire::permission_setup::{Gone, Pair, Reading, VerifiedRow, takes_file};

mod hints;
pub mod local_network;
#[cfg(any(test, feature = "test-support"))]
pub use hints::test_support;
pub use hints::{CLOSE, Hint, Hints, SET_UP};

pub const TITLE: &str = "Computer permissions";
/// What the page is about, for the search of Settings. The page itself
/// doesn't say it: each row that needs something has the button.
pub const ABOUT: &str = "macOS decides these. You change them in System Settings.";
pub const CHECK_AGAIN: &str = "Check again";
pub const OPEN_SETTINGS: &str = "Open System Settings";
pub const SHOW_IN_FINDER: &str = "Show in Finder";
/// The button of a permission that is off. It opens System Settings too.
pub const TURN_ON: &str = "Turn on\u{2026}";
/// Said under a permission whose button did nothing.
pub const PRESS_FAILED: &str = "That didn\u{2019}t work. Press Check again, then try once more.";
/// Under an ability whose list in System Settings opened without the card, so
/// there is no app to drag into it.
pub const NOT_OFFERED: &str =
    "Alfonso couldn\u{2019}t offer the app for this list. Press Open System Settings to try again.";

/// One line in place of the rows, when there are none to show.
pub fn gone(why: Gone) -> &'static str {
    match why {
        Gone::NoLink => concat!(crate::no_link!(), " This can\u{2019}t be checked now."),
        Gone::TooOld => {
            "CortexKit on this Mac can\u{2019}t show its permissions yet. It needs an update."
        }
        Gone::Unreadable => {
            "Couldn\u{2019}t read which permissions CortexKit needs. Press Check again."
        }
        // A program restarting after a grant can briefly leave the list empty.
        Gone::Empty => "The permission list isn’t available yet. Alfonso will check again.",
    }
}

/// In place of [`gone`]'s line when the list has been empty for
/// [`EMPTY_FOR_LONG`]. A restart is over by then, so waiting doesn't help any
/// more, for example because the service takes every installed program for a
/// stranger. A button that calls the doctor stands under it.
pub const STILL_EMPTY: &str =
    "The permission list still isn’t available. The doctor can find out why.";
/// How long an empty list can still be a program that restarts.
pub const EMPTY_FOR_LONG: std::time::Duration = std::time::Duration::from_secs(30);

/// One row of the page: what a Fonso can do with the permissions in it. Mail
/// and Messages are one row, because macOS has one permission for both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Feature {
    ComputerUse,
    Calendar,
    Reminders,
    Contacts,
    MailAndMessages,
    /// Not something a Fonso does: whether Connected Devices may reach other
    /// computers on the same network ([`local_network`]).
    LocalNetwork,
}

impl Feature {
    /// What the check answers for, in the page's order. The local network
    /// isn't in it: that row comes from Connected Devices.
    pub const ALL: [Self; 5] = [
        Self::ComputerUse,
        Self::Calendar,
        Self::Reminders,
        Self::Contacts,
        Self::MailAndMessages,
    ];

    pub fn of(feature: PermissionSetupFeature) -> Self {
        match feature {
            PermissionSetupFeature::ComputerUse => Self::ComputerUse,
            PermissionSetupFeature::Calendar => Self::Calendar,
            PermissionSetupFeature::Reminders => Self::Reminders,
            PermissionSetupFeature::Contacts => Self::Contacts,
            PermissionSetupFeature::Mail | PermissionSetupFeature::Messages => {
                Self::MailAndMessages
            }
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::ComputerUse => "Computer Use",
            Self::Calendar => "Calendar",
            Self::Reminders => "Reminders",
            Self::Contacts => "Contacts",
            Self::MailAndMessages => "Mail and Messages",
            Self::LocalNetwork => "Local network",
        }
    }

    /// Names the row in element keys and in a notification's identifier.
    pub fn key(self) -> &'static str {
        match self {
            Self::ComputerUse => "computer-use",
            Self::Calendar => "calendar",
            Self::Reminders => "reminders",
            Self::Contacts => "contacts",
            Self::MailAndMessages => "mail-and-messages",
            Self::LocalNetwork => "local-network",
        }
    }

    pub fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|feature| feature.key() == key)
    }
}

/// The name macOS `version` uses for `permission` in System Settings.
pub fn permission_name(permission: PermissionSetupPermission, version: (i64, i64)) -> &'static str {
    use PermissionSetupPermission as P;
    match permission {
        P::Accessibility if version >= (27, 3) => "System & App Protection Override",
        P::Accessibility if version >= (27, 0) => "Device Control and Data Access",
        P::Accessibility => "Accessibility",
        P::ScreenRecording if version >= (15, 0) => "Screen & System Audio Recording",
        P::ScreenRecording => "Screen Recording",
        P::InputMonitoring => "Input Monitoring",
        P::Calendars => "Calendars",
        P::Reminders => "Reminders",
        P::Contacts => "Contacts",
        P::FullDiskAccess => "Full Disk Access",
    }
}

/// What the permission is for, or how to answer macOS. Nothing where the name
/// and the state already say it.
fn sentence(permission: PermissionSetupPermission) -> Option<&'static str> {
    use PermissionSetupPermission as P;
    match permission {
        P::Accessibility => Some("Reads and uses the controls of apps."),
        P::ScreenRecording => {
            Some("Sees what is in an app\u{2019}s window. It never records sound.")
        }
        P::InputMonitoring => Some("Notices when you use the mouse or keyboard, and stops."),
        P::Calendars => Some("When macOS asks, choose \u{201c}Allow Full Access\u{201d}."),
        P::Reminders | P::Contacts => None,
        P::FullDiskAccess => Some(
            "macOS has no smaller permission for mail and messages. This one opens your other protected files to the same reader too.",
        ),
    }
}

/// How a state is coloured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Neutral,
    Warning,
    Danger,
}

/// What is known of one permission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The first check hasn't answered yet.
    Checking,
    Allowed,
    /// macOS allows it, and the program takes it up when it next starts.
    AfterRestart,
    Off,
    NotAsked,
    NotAvailable,
    /// The program can't tell without using it.
    CheckedWhenUsed,
    NotKnown,
    /// Nobody can tell: Subconscious couldn't verify the installed program,
    /// and the module doesn't know what macOS allows it.
    CantBeChecked,
    /// The permission is missing, and Subconscious couldn't verify the
    /// installed program, so no file is offered for it.
    CantBeSetUp,
}

/// The order in which a row takes the state of its permissions, after the
/// ones that are off.
const ORDER: [State; 8] = [
    State::Checking,
    State::AfterRestart,
    State::NotAsked,
    State::NotAvailable,
    State::CheckedWhenUsed,
    State::NotKnown,
    State::CantBeChecked,
    State::CantBeSetUp,
];

impl State {
    /// The state of a permission whose program is verified, once a check
    /// answered `answer`. No answer is never read as allowed, nor as off.
    fn answered(
        permission: PermissionSetupPermission,
        answer: Option<&PermissionStatusRow>,
    ) -> Self {
        use PermissionSetupPermission as P;
        let Some(answer) = answer else {
            return Self::NotKnown;
        };
        match answer.state {
            PermissionStatusState::Granted if answer.relaunch_required == Some(true) => {
                Self::AfterRestart
            }
            PermissionStatusState::Granted => Self::Allowed,
            PermissionStatusState::Denied => Self::Off,
            // A program gets into these lists by its file, so being absent
            // from one is the same to the person as being off. macOS itself
            // asks for the others.
            PermissionStatusState::NotRequested if takes_file(permission) => Self::Off,
            PermissionStatusState::NotRequested => Self::NotAsked,
            PermissionStatusState::Unavailable => Self::NotAvailable,
            PermissionStatusState::Unknown => match permission {
                P::Calendars | P::Reminders | P::Contacts | P::FullDiskAccess => {
                    Self::CheckedWhenUsed
                }
                P::Accessibility | P::ScreenRecording | P::InputMonitoring => Self::NotKnown,
            },
        }
    }

    /// One state for several: allowed only when all of them are.
    fn of_all(states: &[Self]) -> Self {
        if states.contains(&Self::Off) {
            return Self::Off;
        }
        ORDER
            .into_iter()
            .find(|state| states.contains(state))
            .unwrap_or(if states.is_empty() {
                Self::NotKnown
            } else {
                Self::Allowed
            })
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Checking => "Checking\u{2026}",
            Self::Allowed => "Allowed",
            Self::AfterRestart => "Allowed after a restart",
            Self::Off => "Off",
            Self::NotAsked => "Not asked yet",
            Self::NotAvailable => "Not available on this Mac",
            Self::CheckedWhenUsed => "Checked when used",
            Self::NotKnown => "Not known",
            Self::CantBeChecked => "Can\u{2019}t be checked",
            Self::CantBeSetUp => "Can\u{2019}t be set up",
        }
    }

    pub fn tone(self) -> Tone {
        match self {
            Self::Allowed => Tone::Good,
            Self::Off => Tone::Warning,
            Self::CantBeSetUp => Tone::Danger,
            Self::Checking
            | Self::AfterRestart
            | Self::NotAsked
            | Self::NotAvailable
            | Self::CheckedWhenUsed
            | Self::NotKnown
            | Self::CantBeChecked => Tone::Neutral,
        }
    }

    /// Whether what the permission is for helps here. Where macOS allows it
    /// already, or nothing can be done on the page, the words only take room.
    fn wants_words(self) -> bool {
        !matches!(
            self,
            Self::Allowed | Self::AfterRestart | Self::CantBeChecked | Self::CantBeSetUp
        )
    }

    /// Whether System Settings is where the person goes on from here.
    fn leads_to_settings(self) -> bool {
        matches!(self, Self::Off | Self::CheckedWhenUsed | Self::NotKnown)
    }
}

/// One permission of an open row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub guide: Guide,
    pub permission: PermissionSetupPermission,
    /// Its name in System Settings.
    pub name: &'static str,
    /// What it is for, while the person may have to decide on it.
    pub sentence: Option<&'static str>,
    pub state: State,
    /// What the state means, where the word alone doesn't say.
    pub note: Option<String>,
    /// What the way to System Settings acts on. None where there is none.
    pub press: Option<VerifiedRow>,
    /// The program the permission is for, also while it is allowed: a program
    /// that still can't read what it needs sends the person back to its list.
    pub program: Option<VerifiedRow>,
    /// The button asks macOS through the program before opening Settings.
    pub asks_macos: bool,
    /// Whether the last press on this permission did nothing.
    pub failed: bool,
}

/// How a program that macOS doesn't list yet gets into the list, for people
/// who can't drag it from the floating guide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finder {
    pub words: String,
    /// The file that Show in Finder shows.
    pub press: VerifiedRow,
}

/// One row of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub feature: Feature,
    /// The state at the end of the row, for all of its permissions.
    pub words: String,
    pub tone: Tone,
    /// Whether the person has something to do or to know here, so the row
    /// is open when the page opens.
    pub needs: bool,
    pub lines: Vec<Line>,
    /// Said once for all of its permissions, since they are one program's.
    pub finder: Option<Finder>,
}

impl Row {
    /// What a screen reader says for the closed or open row.
    pub fn spoken(&self) -> String {
        format!("{}, {}", self.feature.name(), self.words)
    }
}

/// What came of the presses since the last check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Presses {
    /// Rows whose program turned out not to be the verified one. It counts for
    /// every row of the same program.
    pub unverified: Vec<VerifiedRow>,
    /// The row whose press last did nothing.
    pub failed: Option<VerifiedRow>,
    /// Try the new request until the connection says it doesn't offer it.
    pub may_request: bool,
    /// What a request learned that a status check may not be able to read.
    pub requested: Vec<Requested>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requested {
    pub row: VerifiedRow,
    pub answer: PermissionStatusRow,
    /// Reads already on their way when this answer arrived aren't newer.
    pub after_read: u64,
}

impl Presses {
    pub fn take_read(&mut self, serial: u64, reading: &Reading) {
        self.requested.retain(|requested| {
            let Some((module, row)) = reading.rows().find(|(module, row)| {
                VerifiedRow::of(module, row).as_ref() == Some(&requested.row)
            }) else {
                return false;
            };
            // Some macOS permissions always say unknown in a status read,
            // even after the program got a definite answer by asking.
            serial <= requested.after_read
                || !reading
                    .answer(module, row)
                    .is_some_and(|answer| answer.state != PermissionStatusState::Unknown)
        });
    }
}

/// The page's rows for what `reading` holds, on macOS `version`. A feature
/// that isn't served has no row.
pub fn rows(reading: &Reading, presses: &Presses, version: (i64, i64)) -> Vec<Row> {
    Feature::ALL
        .into_iter()
        .filter_map(|feature| row(feature, reading, presses, version))
        .collect()
}

/// The same under an ability whose app can't be offered for its list. Without
/// it the row would send the person to add an app that nobody can hand them.
pub const UNVERIFIED: &str = concat!(
    "CortexKit couldn\u{2019}t verify ",
    crate::module_name!(CEREBELLUM),
    " on this Mac. Run the check on the CortexKit page."
);

/// Why some rows have no state or no button: Subconscious couldn't verify the
/// installed program. Said once above the rows, since they are all one
/// program's.
pub fn unverified(rows: &[Row]) -> Option<&'static str> {
    let any = |state| {
        rows.iter()
            .flat_map(|row| &row.lines)
            .any(|line| line.state == state)
    };
    if any(State::CantBeSetUp) {
        Some(UNVERIFIED)
    } else if any(State::CantBeChecked) {
        Some(concat!(
            "CortexKit couldn\u{2019}t verify ",
            crate::module_name!(CEREBELLUM),
            " on this Mac, so it can\u{2019}t say what macOS allows."
        ))
    } else {
        None
    }
}

fn row(feature: Feature, reading: &Reading, presses: &Presses, version: (i64, i64)) -> Option<Row> {
    // Two processes can list the same permission during an update. Mail and
    // Messages share a program, but not a folder on macOS 27.3 and later.
    let mut permissions: Vec<(PermissionSetupPermission, Guide, Vec<Source<'_>>)> = Vec::new();
    for (module, row) in reading.rows() {
        if Feature::of(row.feature) != feature {
            continue;
        }
        // Control normally covers watching the keyboard and mouse. Only an
        // explicit denial needs another step. A grant waiting on a restart
        // still needs its status, but never a button to grant it again.
        let answer = reading.answer(module, row);
        if row.permission == PermissionSetupPermission::InputMonitoring
            && !answer.is_some_and(|a| {
                a.state == PermissionStatusState::Denied
                    || (a.state == PermissionStatusState::Granted
                        && a.relaunch_required == Some(true))
            })
        {
            continue;
        }
        let verified = VerifiedRow::of(module, row)
            .filter(|row| !presses.unverified.iter().any(|gone| gone.same_file(row)));
        let asked = verified.as_ref().and_then(|row| {
            presses
                .requested
                .iter()
                .find(|requested| &requested.row == row)
        });
        let pair = verified.as_ref().and_then(Pair::of);
        let answer = asked.map(|asked| &asked.answer).or(answer);
        let source = Source {
            state: if reading.was_checked() || asked.is_some() {
                let answered = State::answered(row.permission, answer);
                match answered {
                    State::Allowed | State::AfterRestart => answered,
                    State::CheckedWhenUsed | State::NotKnown if verified.is_none() => {
                        State::CantBeChecked
                    }
                    _ if verified.is_none() => State::CantBeSetUp,
                    _ => answered,
                }
            } else {
                State::Checking
            },
            listed: reading.name_of(row.program),
            registered: asked.is_some() && pair == Some(Pair::Screen),
            verified,
        };
        let guide = Guide::for_row(row.feature, row.permission, version);
        match permissions
            .iter_mut()
            .find(|(permission, which, _)| *permission == row.permission && *which == guide)
        {
            Some((_, _, sources)) => sources.push(source),
            None => permissions.push((row.permission, guide, vec![source])),
        }
    }
    if permissions.is_empty() {
        return None;
    }
    if feature == Feature::ComputerUse {
        use PermissionSetupPermission as P;
        permissions.sort_by_key(|(permission, ..)| match permission {
            P::Accessibility => 0,
            P::ScreenRecording => 1,
            _ => 2,
        });
    }
    let (lines, finders): (Vec<Line>, Vec<Option<Finder>>) = permissions
        .into_iter()
        .map(|(permission, guide, sources)| line(permission, guide, sources, presses, version))
        .unzip();
    let states: Vec<State> = lines.iter().map(|line| line.state).collect();
    let state = State::of_all(&states);
    let off = states.iter().filter(|state| **state == State::Off).count();
    Some(Row {
        feature,
        words: if off > 0 && lines.len() > 1 {
            format!("{off} of {} off", lines.len())
        } else {
            state.words().to_owned()
        },
        tone: state.tone(),
        needs: off > 0 || states.contains(&State::CantBeSetUp),
        lines,
        finder: finders.into_iter().flatten().next(),
    })
}

/// One of the inventory's rows behind a permission.
struct Source<'a> {
    state: State,
    /// What macOS's lists call the program, where the check could tell.
    listed: Option<&'a str>,
    registered: bool,
    verified: Option<VerifiedRow>,
}

fn line(
    permission: PermissionSetupPermission,
    guide: Guide,
    sources: Vec<Source<'_>>,
    presses: &Presses,
    version: (i64, i64),
) -> (Line, Option<Finder>) {
    let states: Vec<State> = sources.iter().map(|source| source.state).collect();
    let state = State::of_all(&states);
    // The row the state came from, which is the one a press must act on.
    let source = sources.into_iter().find(|source| source.state == state);
    let listed = source.as_ref().and_then(|source| source.listed);
    let registered = source.as_ref().is_some_and(|source| source.registered);
    let asks_macos = presses.may_request
        && matches!(
            state,
            State::Off | State::NotAsked | State::CheckedWhenUsed | State::NotKnown
        )
        && source
            .as_ref()
            .and_then(|source| source.verified.as_ref())
            .and_then(Pair::of)
            .is_some();
    let program = source.and_then(|source| source.verified);
    let press = program
        .clone()
        .filter(|_| state.leads_to_settings() || asks_macos);
    // A program with a switch to turn on is in the list already.
    let finder = press
        .clone()
        .filter(|_| !registered && takes_file(permission) && guide != Guide::Monitoring)
        .map(|press| Finder {
            // Never a name that may not be the one that stands there.
            words: format!(
                "If {} isn\u{2019}t in the list, add it from Finder.",
                listed.unwrap_or("the app")
            ),
            press,
        });
    let line = Line {
        guide,
        permission,
        name: match guide {
            Guide::MailFolders => "Mail folders",
            Guide::MessageFolders => "Messages folders",
            _ => permission_name(permission, version),
        },
        sentence: match guide {
            Guide::MailFolders => Some(
                "Mail contains your email. The Accounts folder adds account names and addresses.",
            ),
            Guide::MessageFolders => Some(
                "Messages contains your conversations. The AddressBook folder adds contact names.",
            ),
            Guide::Control => Some(
                "This gives Browser and Computer Use control of your Mac and access to all your data. macOS has no smaller permission that works. Your Fonsos don’t get it: they can still use only what you allow in Alfonso.",
            ),
            Guide::List | Guide::Listed | Guide::Monitoring => sentence(permission),
        }
        .filter(|_| state.wants_words()),
        state,
        note: match state {
            State::AfterRestart => Some(
                "Browser and Computer Use restarts by itself when no Fonso is using it.".into(),
            ),
            State::NotAvailable => Some("CortexKit couldn’t check this permission.".into()),
            _ => None,
        },
        failed: press.is_some() && press == presses.failed,
        press,
        program,
        asks_macos,
    };
    (line, finder)
}

#[cfg(test)]
mod tests;
