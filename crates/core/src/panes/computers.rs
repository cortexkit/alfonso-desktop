//! The Computers pane: this computer, the account's computers, and paired phones and apps.

/// Unpairing and changing what a paired computer may use.
pub mod actions;
/// Putting this computer into the account the app is in.
pub mod add_here;
pub mod add_phone;
/// Deleting the CortexKit account from this app.
pub mod deletion;
/// The app's account area and its pairing with other computers.
pub mod desktop;
pub mod device_access;
/// The cards at the top of the place about the hub the computers share.
pub mod hub;
pub mod introductions;
/// Settling which computer the person's computers share things through.
pub mod main_computer;
/// Pairing this app, or a phone or app, with several computers in one step.
pub mod one_step;
/// What a computer's row goes on to once the two computers are paired.
pub mod onward;
/// Pairing this computer with another computer of the account, in its row.
pub mod pairing;
/// Choosing, adding and confirming a phone or desktop app on another computer.
pub mod remote;
/// Removing a lost computer or phone from the account.
pub mod removal;
/// Renaming this computer from its row.
pub mod rename;
/// Taking the app itself along when this computer is paired with another.
pub mod together;
/// Unpairing a computer together with the phones and apps it added here.
pub mod unpair;

use crate::clock::Zone;
use crate::{
    computer_labels::{Called, Names},
    model::last_activity,
    wire::{
        computers::{AppVersion, Candidate, Candidates, Computers, Device, Inventory, Share},
        remote_pairing::Class,
    },
};

/// The widest the scrolling column grows, in points.
pub const COLUMN: f32 = 720.;
/// Row identity for the local computer, distinct from the account's fingerprints.
pub const LOCAL_ROW: &str = "this-computer";

/// What replaces an account list that was not read or has no computers to show.
#[derive(Debug, PartialEq, Eq)]
pub enum Notice<'a> {
    Reading,
    Failed(&'a str),
    WaitingForAccount,
    Empty,
}

impl<'a> Notice<'a> {
    /// Text for the list's state.
    pub fn words(&self) -> &str {
        match self {
            Self::Reading => "Reading…",
            Self::Failed(words) => words,
            Self::WaitingForAccount => {
                "Your other computers show here once this computer is in your account."
            }
            Self::Empty => "No other computers on this account.",
        }
    }

    /// The notice while this computer has just been put into the account
    /// (`joining`). Connected Devices learns of it some seconds later, and
    /// until then has no list or refuses one, which says nothing yet.
    pub fn while_joining(self, joining: bool) -> Self {
        match self {
            Self::Failed(_) | Self::WaitingForAccount if joining => Self::Reading,
            other => other,
        }
    }
}

/// The notice, if any, for the account list the app has read so far.
fn notice(held: &Computers) -> Option<Notice<'_>> {
    match &held.read {
        None => Some(Notice::Reading),
        Some(Err(words)) => Some(Notice::Failed(words)),
        Some(Ok(list)) if list.registry != "synced" => Some(Notice::WaitingForAccount),
        Some(Ok(list)) if list.devices.is_empty() => Some(Notice::Empty),
        Some(Ok(_)) => None,
    }
}

/// The Computers pane either has a notice alone or a recessed column, at any size.
/// `D` is what the front end knows of the app's account state, independently of the list.
pub enum View<'a, D> {
    Notice(Notice<'a>),
    Column {
        /// The first row, once the inventory has identified this computer.
        local: Option<ThisComputer>,
        desktop: Option<D>,
        /// A notice for the account's list, independent of its local row.
        message: Option<Notice<'a>>,
        /// The account's list, when it reached this computer.
        list: Option<&'a Candidates>,
    },
}

/// The facts that can be shown even if one of the reads hasn't answered yet.
pub fn view<D>(held: &Computers, desktop: Option<D>) -> View<'_, D> {
    let message = notice(held);
    let local = this_computer(held);
    let list = held.read.as_ref().and_then(|list| list.as_ref().ok());
    if local.is_none()
        && desktop.is_none()
        && let Some(message) = message
    {
        View::Notice(message)
    } else {
        View::Column {
            local,
            desktop,
            message,
            list,
        }
    }
}

/// What the page calls a computer that gave no name.
pub const UNNAMED: &str = "Unnamed computer";

/// What the page calls the computer `id`.
pub fn called<'a>(held: &'a Computers, id: &str) -> &'a str {
    held.names().label(id).unwrap_or(UNNAMED)
}

/// The label used before the daemon's short device fingerprint.
pub const PAIRING_ID: &str = "Pairing id";
/// The key that copies the open row's pairing id.
pub const COPY_ID_KEY: &str = "y";
pub const CONNECTION: &str = "Connection";
pub const VERSION: &str = "Version";

// Keep device versions out of the shipped app until their wording and layout are approved.
const OFFERED: bool = false;

/// Whether a phone's or an app's row shows the version the device named.
/// Always on in tests and in `sample` windows (pictures of sample data);
/// off for people until [`OFFERED`] turns it on.
pub fn versions_offered(sample: bool) -> bool {
    OFFERED || sample || cfg!(any(test, feature = "test-support"))
}

/// How a version a phone or app named for itself reads: `1.1 (553)`, or only
/// `1.1` when `build` equals `version`. Only repeated as it was said, never
/// compared with another version or used to decide anything.
pub fn version_words(version: &AppVersion) -> String {
    if version.build == version.version {
        version.version.clone()
    } else {
        format!("{} ({})", version.version, version.build)
    }
}

/// A phone's or an app's resting summary with its version after it, behind
/// the same middle dot that separates the words already there.
pub fn summary_with_version(summary: &str, version: Option<&str>) -> String {
    match version {
        Some(version) => format!("{summary} \u{b7} {version}"),
        None => summary.to_owned(),
    }
}

/// The inventory row for the computer the app is running on.
pub struct ThisComputer {
    pub summary: &'static str,
    /// What it is called, and the same in full.
    pub name: String,
    pub whole: String,
    /// The computer's pairing identifier in groups of four, as the person
    /// compares it with another screen.
    pub pairing_id: String,
    /// The same identifier without the spaces, as a `ck` command takes it.
    pub fingerprint: String,
    /// macOS refuses this computer the local network, which the row says in
    /// the words of `computer_permissions::local_network`.
    pub local_network_refused: bool,
}

/// Names this computer once its inventory includes its pairing id.
pub fn this_computer(held: &Computers) -> Option<ThisComputer> {
    let inventory = held.inventory.as_ref()?;
    let fingerprint = inventory.fingerprint.clone()?;
    let called = held.names().here();
    let words = |of: fn(&Called) -> &str| called.map_or("Not in an account yet", of).to_owned();
    Some(ThisComputer {
        summary: "This computer",
        name: words(Called::label),
        whole: words(Called::whole),
        pairing_id: grouped(&fingerprint),
        fingerprint,
        local_network_refused: inventory.local_network_refused,
    })
}

/// A short device fingerprint in groups of four, for reading aloud or comparing.
fn grouped(fingerprint: &str) -> String {
    fingerprint
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The account's paired, other and removed computers, each in the daemon's order.
/// A state this app does not know counts as on the account.
fn sections(devices: &[Candidate]) -> [Vec<Candidate>; 3] {
    let of =
        |pick: &dyn Fn(&str) -> bool| devices.iter().filter(|d| pick(&d.state)).cloned().collect();
    [
        of(&|s| s == "paired"),
        of(&|s| s != "paired" && s != "unavailable"),
        of(&|s| s == "unavailable"),
    ]
}

/// The removed computers' fold control, present even when their rows are hidden.
pub struct Fold {
    pub open: bool,
    /// The control's words, which name what a press does: show or hide.
    pub label: &'static str,
}

pub fn removed_fold(list: &Candidates, show_removed: bool) -> Option<(String, Fold)> {
    let count = list
        .devices
        .iter()
        .filter(|c| c.state == "unavailable")
        .count();
    (count > 0).then(|| {
        (
            format!("Removed · {count}"),
            Fold {
                open: show_removed,
                label: if show_removed {
                    "Hide removed computers"
                } else {
                    "Show removed computers"
                },
            },
        )
    })
}

/// The account computers the cursor can reach, in row order.
pub fn shown(held: &Computers, show_removed: bool) -> Vec<Candidate> {
    let Some(Ok(list)) = &held.read else {
        return Vec::new();
    };
    let [mut paired, others, removed] = sections(&list.devices);
    paired.extend(others);
    if show_removed {
        paired.extend(removed);
    }
    paired
}

/// Whether a computer row remains in the list (phones and apps are separate).
pub fn shows_computer(held: &Computers, show_removed: bool, id: &str) -> bool {
    if id == LOCAL_ROW {
        return local_id(held).is_some();
    }
    held.read
        .as_ref()
        .and_then(|list| list.as_ref().ok())
        .is_some_and(|list| {
            list.devices
                .iter()
                .any(|c| c.fingerprint == id && (show_removed || c.state != "unavailable"))
        })
}

fn local_id(held: &Computers) -> Option<&'static str> {
    held.inventory
        .as_ref()?
        .fingerprint
        .as_ref()
        .map(|_| LOCAL_ROW)
}

/// The implicit cursor starts on the first row, without opening it.
pub fn cursor<'a>(
    held: &'a Computers,
    picked: Option<&'a str>,
    show_removed: bool,
) -> Option<&'a str> {
    picked.or_else(|| local_id(held)).or_else(|| {
        let devices = &held.read.as_ref()?.as_ref().ok()?.devices;
        devices
            .iter()
            .find(|c| c.state == "paired")
            .or_else(|| devices.iter().find(|c| c.state != "unavailable"))
            .or_else(|| devices.first().filter(|_| show_removed))
            .map(|c| c.fingerprint.as_str())
    })
}

/// Which account computer the held cursor resolves to. No pick starts on the
/// first computer; an explicit pick that is no longer visible does not.
pub fn picked<'a>(shown: &'a [Candidate], cursor: Option<&str>) -> Option<&'a Candidate> {
    match cursor {
        Some(id) => shown.iter().find(|c| c.fingerprint == id),
        None => shown.first(),
    }
}

/// The inventory entry for an account computer, once the devices watch has sent it.
pub fn details<'a>(inventory: Option<&'a Inventory>, fingerprint: &str) -> Option<&'a Device> {
    inventory?
        .devices
        .iter()
        .find(|d| d.fingerprint == fingerprint)
}

fn listed_devices(devices: &[Device]) -> impl Iterator<Item = &Device> {
    devices
        .iter()
        .filter(|d| d.class == "phone" || d.class == "app")
}

/// The phone or app the cursor is explicitly on.
pub fn picked_device(held: &Computers, cursor: Option<&str>) -> Option<Device> {
    let id = cursor?;
    listed_devices(&held.inventory.as_ref()?.devices)
        .find(|d| d.fingerprint == id)
        .cloned()
}

/// Whether this computer is in the account and its list of computers has
/// arrived, so that a computer missing there can be told what to do.
pub fn in_account(held: &Computers) -> bool {
    matches!(&held.read, Some(Ok(list)) if list.registry == "synced")
}

/// The commands that bring a computer into the account's list.
pub const SETUP_COMMAND: &str = "ck setup";
pub const LOGIN_COMMAND: &str = "ck account login";

/// What to do about a computer that isn't in the list, in two lines, each
/// around its command: the words before it, the command, the words after it.
pub const MISSING: [(&str, &str, &str); 2] = [
    ("Is a computer missing? Run", SETUP_COMMAND, "on it."),
    (
        "If CortexKit is already set up there, run",
        LOGIN_COMMAND,
        "",
    ),
];

/// The next cursor position, through `cards`, the stops on the cards above the
/// list, then the shown computers and then phones and apps. With no cursor
/// held, the cursor is on the first computer, not a card. Movement clamps
/// at the ends; the two extreme steps jump there directly.
pub fn step(
    held: &Computers,
    show_removed: bool,
    cards: &[String],
    cursor: Option<&str>,
    by: isize,
) -> Option<String> {
    let computers = shown(held, show_removed);
    let devices = held
        .inventory
        .as_ref()
        .map_or(&[][..], |i| i.devices.as_slice());
    let shown: Vec<_> = cards
        .iter()
        .map(String::as_str)
        .chain(local_id(held))
        .chain(computers.iter().map(|c| c.fingerprint.as_str()))
        .chain(listed_devices(devices).map(|d| d.fingerprint.as_str()))
        .collect();
    let last = shown.len().checked_sub(1)?;
    let at = match cursor {
        Some(id) => shown.iter().position(|f| *f == id),
        None => Some(cards.len().min(last)),
    };
    let next = match (by, at) {
        (isize::MIN, _) => 0,
        (isize::MAX, _) => last,
        (by, Some(at)) => at.saturating_add_signed(by).min(last),
        (_, None) => 0,
    };
    Some(shown[next].to_owned())
}

/// Local keys that navigate without starting a pairing or changing access.
pub enum Navigation {
    Step(isize),
    ToggleRemoved,
    Disclosure(Disclosure),
}

#[derive(Clone, Copy)]
pub enum Disclosure {
    Toggle,
    Open,
    Close,
}

impl Disclosure {
    pub fn opens(self, open: bool) -> bool {
        match self {
            Self::Toggle => !open,
            Self::Open => true,
            Self::Close => false,
        }
    }
}

/// A cursor or section-fold command for a plain pane key.
pub fn navigation(key: &str) -> Option<Navigation> {
    Some(match key {
        "down" | "j" => Navigation::Step(1),
        "up" | "k" => Navigation::Step(-1),
        "home" => Navigation::Step(isize::MIN),
        "end" => Navigation::Step(isize::MAX),
        "e" => Navigation::ToggleRemoved,
        "enter" => Navigation::Disclosure(Disclosure::Toggle),
        "right" => Navigation::Disclosure(Disclosure::Open),
        "left" => Navigation::Disclosure(Disclosure::Close),
        _ => return None,
    })
}

/// An operating system's display name, or the received name for a system this app does not know.
pub fn platform(word: &str) -> String {
    match word {
        "macos" => "macOS".into(),
        "ios" => "iOS".into(),
        "android" => "Android".into(),
        "windows" => "Windows".into(),
        "linux" => "Linux".into(),
        other => other.into(),
    }
}

/// How a paired computer is connected. An idle connection is up because it resumes on demand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Up,
    Coming,
    Down,
    /// A state newer than this app, which it does not judge.
    Unknown,
}

/// Whether files may be read from a paired computer before anybody asked to
/// see them, by what this computer last heard of `device`. An idle
/// connection isn't woken for it, one that isn't up can't carry it, and the
/// relay is slow and shared. Nothing heard is no reason against it: whoever
/// asks holds a link that works.
pub fn may_read_ahead(device: Option<&Device>) -> bool {
    device.is_none_or(|device| {
        device.tunnel == "established" && device.carrier.as_deref() != Some("relay")
    })
}

fn connection(device: &Device) -> (String, Link) {
    match device.tunnel.as_str() {
        "established" if device.carrier.as_deref() == Some("relay") => {
            ("Connected through the relay".into(), Link::Up)
        }
        "established" => ("Connected".into(), Link::Up),
        "dormant" => ("Connected, idle".into(), Link::Up),
        "dialing" => ("Connecting…".into(), Link::Coming),
        "awaiting_dial" => ("Waiting for it to connect".into(), Link::Coming),
        closed if closed.starts_with("closed:") => {
            let words = match &closed["closed:".len()..] {
                "" | "not_running" => "Not connected".to_string(),
                "unpaired" => "Unpaired".into(),
                "fed_suspended" => "Suspended".into(),
                reason => format!("Not connected: {}", reason.replace('_', " ")),
            };
            (words, Link::Down)
        }
        other => (other.replace('_', " "), Link::Unknown),
    }
}

/// What a paired computer's row says of its connection while it isn't
/// connected, and when it was last heard from, if that is known, for a line of
/// its own: by what this computer last heard of `device`. None while it is
/// connected, and none where nothing was heard of it or a state newer than this
/// app: that isn't "not connected". The app's own link can't stand in there,
/// since the account gives one also to a computer that is off.
pub fn not_connected(
    device: Option<&Device>,
    now: i64,
    zone: Zone,
) -> Option<(String, Option<String>)> {
    let device = device?;
    let (words, Link::Down | Link::Coming) = connection(device) else {
        return None;
    };
    Some((words, device.last_seen.map(|at| last_heard(now, at, zone))))
}

fn last_heard(now: i64, at: i64, zone: Zone) -> String {
    format!("Last heard from {}", last_activity(now, at, zone))
}

/// Whether Callosum says that the account service can't reach `computer`.
fn offline(computer: &Candidate) -> bool {
    computer.online == Some(false)
}

/// Whether `computer` was paired here, then removed from the account, and has
/// joined it again. That ended the pairing: the account offers the computer for
/// a new one, and Callosum still lists the old one as set aside.
pub fn needs_pairing_again(computer: &Candidate, device: Option<&Device>) -> bool {
    computer.state == "available"
        && device.is_some_and(|device| device.trust.as_deref() == Some("suspended"))
}

/// What an unpaired computer's row says of its reach by the account service.
/// That is not a link between the two computers, so the row never says
/// "Connected" or "Not connected" for it and its mark stays hollow (not
/// paired). Only `online: false` adds a word after "Not paired", with when
/// the service last saw it where `last_seen_ms` is given. `online: true`
/// and a missing `online` leave "Not paired" as it is: being online is
/// expected, and not known is never shown as offline. One that has to be paired
/// again says that in place of "Not paired".
fn available_status(computer: &Candidate, device: Option<&Device>, now: i64, zone: Zone) -> String {
    let words = if needs_pairing_again(computer, device) {
        "Needs to be paired again"
    } else {
        "Not paired"
    };
    if !offline(computer) {
        return words.into();
    }
    match computer.last_seen_ms {
        // `last_activity` also words a timestamp ahead of this computer's
        // clock as "just now", never as a time in the future.
        Some(at) => format!(
            "{words} \u{b7} Offline, last seen {}",
            last_activity(now, at, zone)
        ),
        None => format!("{words} \u{b7} Offline"),
    }
}

/// A pairing offer in the account area names only a reachable computer.
pub fn connected(device: Option<&Device>) -> bool {
    device.is_some_and(|d| matches!(d.tunnel.as_str(), "established" | "dormant"))
}

/// The kind of status mark beside a computer's name.
pub enum Mark {
    Paired(Link),
    Unpaired,
    Removed,
}

/// An account computer's summary and, only when open, its details.
pub struct Card {
    pub name: String,
    /// The status beside the name: the system it runs and how it is connected,
    /// or for an unpaired computer that it isn't paired, adding that it is
    /// offline (and since when, if known) when Callosum says it isn't online.
    pub summary: String,
    /// The dot before the name, by the computer's place in the account and
    /// its connection.
    pub mark: Mark,
    /// The additional lines and controls hidden behind the row.
    pub detail: Option<Detail>,
}

/// What an open account computer's row shows below its heading.
pub struct Detail {
    pub connection: String,
    /// When the computer was last heard from, shown only while it cannot
    /// be reached and only when a time was reported.
    pub heard: Option<String>,
    pub pairing_id: String,
    /// The heading over the switches, on a computer that has any.
    pub sharing_caption: Option<String>,
    /// What this computer shares with the other one, a switch for each.
    pub switches: Vec<(Share, Switch)>,
    /// Whether the other computer may add phones, and desktop apps, to
    /// this one, a switch for each.
    pub permissions: Vec<(Class, Switch)>,
    pub buttons: Vec<RowButton>,
}

/// A button in the row, bound to the same action as its pane key.
pub struct RowButton {
    pub label: String,
    key: &'static str,
    /// The key as the row shows it beside the button, where it does.
    pub cap: Option<&'static str>,
    pub enabled: bool,
}

impl RowButton {
    pub fn action(&self) -> Option<actions::ActionKey> {
        if self.key == removal::KEY {
            return Some(actions::ActionKey::Remove);
        }
        actions::row_action(self.key)
    }
}

/// An account computer's row and, when open, its expanded contents.
pub fn card(
    computer: &Candidate,
    device: Option<&Device>,
    open: bool,
    local: &str,
    has_link: bool,
    now: i64,
    zone: Zone,
) -> Card {
    let paired = computer.state == "paired";
    let (status, mark) = match computer.state.as_str() {
        "paired" => {
            let (words, link) = device
                .map(connection)
                .unwrap_or_else(|| ("Paired".into(), Link::Unknown));
            (words, Mark::Paired(link))
        }
        "available" => (
            available_status(computer, device, now, zone),
            Mark::Unpaired,
        ),
        "unavailable" => ("Removed from the account".into(), Mark::Removed),
        other => (other.replace('_', " "), Mark::Unpaired),
    };
    let summary_status = match status.as_str() {
        "Connected through the relay" => "Connected",
        other => other,
    };
    let suffix = if has_link {
        " · Its Fonsos show in this app"
    } else {
        ""
    };
    let summary = format!(
        "{} · {summary_status}{suffix}",
        platform(&computer.platform)
    );
    let detail = open.then(|| {
        // A connected device's last-seen timestamp can age without a fresh
        // snapshot. Only show it once the device is down or reconnecting.
        let heard = device
            .and_then(|d| d.last_seen)
            .filter(|_| matches!(mark, Mark::Paired(Link::Down | Link::Coming)))
            .map(|at| last_heard(now, at, zone));
        let switches: Vec<_> = device
            .filter(|_| paired)
            .and_then(|d| d.shares.as_ref())
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(index, share)| (share.clone(), share_switch(share, index, false)))
            .collect();
        let permissions = if paired {
            permission_switches(device, switches.len(), false, local)
        } else {
            Vec::new()
        };
        let buttons = if paired {
            vec![
                RowButton {
                    label: format!("Add a phone or app to {}", computer.name),
                    key: "a",
                    cap: None,
                    enabled: true,
                },
                RowButton {
                    label: format!("Unpair {}", computer.name),
                    key: "u",
                    cap: None,
                    enabled: true,
                },
            ]
        } else {
            Vec::new()
        };
        Detail {
            connection: match status.as_str() {
                "Connected through the relay" => "Through the relay".into(),
                "Connected" => "Direct".into(),
                _ => status,
            },
            heard,
            pairing_id: grouped(&computer.fingerprint),
            sharing_caption: (!switches.is_empty() || !permissions.is_empty())
                .then(|| format!("What {} may do on {local}", computer.name)),
            switches,
            permissions,
            buttons,
        }
    });
    Card {
        name: computer.name.clone(),
        summary,
        mark,
        detail,
    }
}

/// The look and interaction of a sharing control at rest.
pub enum Control {
    Plain,
    Primary,
    Hold,
}

/// The colour role of a sharing switch's state line.
pub enum SwitchTone {
    Off,
    On,
    Review,
}

/// One switch on the picked computer's card, including its action and keyboard hint.
pub struct Switch {
    /// What the switch is about.
    pub label: String,
    /// Its state in a word: on, off, or waiting for review.
    pub status: &'static str,
    pub tone: SwitchTone,
    /// The button's words, which name what a press does next.
    pub action: &'static str,
    /// Whether that button is pressed or held.
    pub control: Control,
    /// The key that does the same, shown beside the button.
    pub key: Option<String>,
}

fn switch_key(index: usize) -> Option<String> {
    (index < 9).then(|| (index + 1).to_string())
}

/// Whether a press turns a share on: off shares and on shares needing review both turn on.
pub fn turns_on(share: &Share) -> bool {
    !share.enabled || share.needs_review
}

/// A module's sharing switch in the order the computer reported it.
pub fn share_switch(share: &Share, index: usize, changing: bool) -> Switch {
    let (status, tone) = match (share.enabled, share.needs_review) {
        (true, true) => ("On · needs review", SwitchTone::Review),
        (true, false) => ("On", SwitchTone::On),
        (false, _) => ("Off", SwitchTone::Off),
    };
    let (action, control) = match (changing, share.enabled, share.needs_review) {
        (true, ..) => ("Changing…", Control::Plain),
        (false, true, true) => ("Review", Control::Primary),
        (false, true, false) => ("Turn off", Control::Plain),
        (false, false, _) => ("Turn on", Control::Primary),
    };
    Switch {
        label: share.label.clone(),
        status,
        tone,
        action,
        control,
        key: switch_key(index),
    }
}

/// Whether a paired computer may add a phone or an app to this computer, respectively.
pub fn allowed(device: Option<&Device>) -> (bool, bool) {
    let classes = device
        .and_then(|d| d.remote_pairing.as_ref())
        .map(|r| r.confirm_classes.as_slice())
        .unwrap_or_default();
    (
        classes.iter().any(|c| c == "phone"),
        classes.iter().any(|c| c == "app"),
    )
}

/// The add-phone and add-app switches, after the computer's sharing switches.
pub fn permission_switches(
    device: Option<&Device>,
    first: usize,
    changing: bool,
    local: &str,
) -> Vec<(Class, Switch)> {
    let (phone, app) = allowed(device);
    [
        (Class::Phone, phone, "Add phones"),
        (Class::App, app, "Add desktop apps"),
    ]
    .into_iter()
    .enumerate()
    .map(|(offset, (class, on, label))| {
        let (status, tone) = if on {
            ("On", SwitchTone::On)
        } else {
            ("Off", SwitchTone::Off)
        };
        let (action, control) = if changing {
            ("Changing…", Control::Plain)
        } else if on {
            ("Turn off", Control::Plain)
        } else {
            ("Hold to turn on", Control::Hold)
        };
        (
            class,
            Switch {
                label: format!("{label} to {local}"),
                status,
                tone,
                action,
                control,
                key: switch_key(first + offset),
            },
        )
    })
    .collect()
}

/// The heading over the phones and apps added to this computer.
pub const PHONES: &str = "Phones and apps";

/// The phones and apps section, following the account's computers.
pub struct Devices {
    pub caption: String,
    pub rows: Vec<DeviceRow>,
}

/// One paired phone or app. Its name also labels the selectable row for a screen reader.
pub struct DeviceRow {
    /// Identifies the row for selection; do not draw it in addition to the name.
    pub fingerprint: String,
    pub picked: bool,
    pub phone: bool,
    pub name: String,
    /// The line under the name: what kind of device it is and which
    /// computer confirmed it, where that is known.
    pub summary: String,
    /// The version the phone or app says it runs (`1.1 (553)`, or `1.1`
    /// alone), when it named one and [`versions_offered`] is on. Drawn after
    /// `summary` and, when the row is open, on a `Version` line of its own.
    pub version: Option<String>,
    /// Why this computer doesn't confirm the phone, where it doesn't.
    pub unproven: Option<add_phone::Unproven>,
    pub vault: Option<Vault>,
}

/// Why a phone added remotely cannot use the vault, and the hold that lets it.
pub struct Vault {
    pub words: String,
    /// The words of the hold that allows it.
    pub action: &'static str,
    /// The key that does the same, shown on the picked row.
    pub key: Option<&'static str>,
}

/// What a phone's or an app's row calls it: the name it reported. One that
/// reported none is named by its kind. Its fingerprint only identifies the
/// row: a person can't read one, and the account's rule is that apps don't
/// show it.
fn device_name(device: &Device) -> String {
    let unnamed = if device.class == "phone" {
        "Unnamed phone"
    } else {
        "Unnamed app"
    };
    device
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(unnamed)
        .to_string()
}

/// What kind of device a phone or an app is, and the system it runs, where
/// that is known.
fn device_kind(device: &Device) -> String {
    let kind = if device.class == "phone" {
        "Phone"
    } else {
        "Desktop app"
    };
    match device.platform.as_deref() {
        Some(word) => format!("{kind} · {}", platform(word)),
        None => kind.into(),
    }
}

/// The phones and apps present in the inventory, including the source of a held phone, when known.
/// `show_version` says whether rows may show the version each device named.
pub fn device_rows(
    devices: &[Device],
    names: &Names,
    picked: Option<&str>,
    show_version: bool,
) -> Option<Devices> {
    let rows: Vec<_> = listed_devices(devices)
        .map(|device| {
            let fingerprint = &device.fingerprint;
            let picked = picked == Some(fingerprint.as_str());
            let phone = device.class == "phone";
            let name = device_name(device);
            let summary = format!("{} · {}", device_kind(device), connection(device).0);
            let version = show_version
                .then(|| device.app_version.as_ref().map(version_words))
                .flatten();
            let vault = (device.vault_held == Some(true)).then(|| {
                let added_by = devices.iter().find(|d| {
                    d.remote_pairing
                        .as_ref()
                        .is_some_and(|r| r.confirmed_devices.iter().any(|f| f == fingerprint))
                });
                let from = added_by
                    .and_then(|d| names.label(&d.fingerprint))
                    .unwrap_or("another computer");
                Vault {
                    words: format!("Added from {from}. It can’t use the vault until you allow it."),
                    action: "Hold to allow vault use",
                    key: picked.then_some("v"),
                }
            });
            DeviceRow {
                fingerprint: fingerprint.clone(),
                picked,
                phone,
                name,
                summary,
                version,
                unproven: add_phone::unproven(device),
                vault,
            }
        })
        .collect();
    (!rows.is_empty()).then(|| Devices {
        caption: format!("{PHONES} · {}", rows.len()),
        rows,
    })
}

#[cfg(test)]
mod tests;
