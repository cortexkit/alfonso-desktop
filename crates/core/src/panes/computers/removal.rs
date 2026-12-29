//! Removing a computer or a phone from the person's account, for one that was
//! lost, sold or given away: what the button on its row, the question, each
//! step after it and the list of keys to change say and offer. The person
//! proves that it's them on a page in the browser, never in this app.
//!
//! Nothing here is connected yet ([`OFFERED`]). Connected Devices will carry
//! a removal out and report its state, and the vault will name the keys that
//! were synced to the device. Both arrive as the types below.

use crate::account_login::Secret;
use crate::clock::{Zone, clock};
use crate::gate::Operation;
use crate::wire::computers::Computers;

use super::desktop::Way;
use super::{
    Card, LOCAL_ROW, RowButton, add_here, details, device_kind, device_name, hub, introductions,
    platform,
};

/// Whether people get these pages. They are finished to look at but not
/// connected: no request starts a removal, nothing reports how one goes, and
/// the vault isn't asked for the keys. Turning this on before that is built
/// would leave a person waiting on "Asking the account service…" forever.
/// The app asks it in one place (`offered` in `src/panes/computers/removal.rs`).
pub const OFFERED: bool = false;

/// The button on the row, and the same button while a removal is on its way.
pub const REMOVE: &str = "Remove from your account\u{2026}";
pub const SHOW: &str = "Show the removal\u{2026}";
/// The pane key that presses it.
pub const KEY: &str = "t";

/// The line in Unpair's question: its words, and the end of the sentence,
/// which is the way to this question.
pub const FROM_UNPAIR: (&str, &str) = (
    "It stays in your account. If you lost it,",
    "remove it from your account instead.",
);
/// What a screen reader calls that way.
pub const FROM_UNPAIR_SPOKEN: &str = "Remove it from your account instead";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Computer,
    Phone,
}

/// The device that is to go. It is kept with its removal, because its row
/// leaves the lists as soon as the account has removed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub fingerprint: String,
    pub name: String,
    pub kind: Kind,
    /// The Fonsos that live on it, as far as this app knows.
    pub fonsos: Vec<String>,
}

/// The device in the row `id`, if it can be removed from the account from
/// here: another computer the account still lists, or a paired phone. Not
/// this computer, which signs out instead, and no desktop app.
///
/// Nothing the app reads says whether a paired phone is in the account, so
/// every one counts; the account service answers for one that isn't.
pub fn device(held: &Computers, id: &str) -> Option<Device> {
    let own = held
        .inventory
        .as_ref()
        .and_then(|inventory| inventory.fingerprint.as_deref());
    if id == LOCAL_ROW || own == Some(id) {
        return None;
    }
    let listed = held.read.as_ref().and_then(|read| read.as_ref().ok());
    if let Some(row) = listed.and_then(|list| list.devices.iter().find(|d| d.fingerprint == id)) {
        return (row.state != "unavailable").then(|| Device {
            fingerprint: id.to_owned(),
            name: super::called(held, id).to_owned(),
            kind: Kind::Computer,
            fonsos: Vec::new(),
        });
    }
    details(held.inventory.as_ref(), id)
        .filter(|device| {
            device.class == "phone" && device.trust.as_deref().is_none_or(|t| t == "verified")
        })
        .map(|device| Device {
            fingerprint: id.to_owned(),
            name: device_name(device.name.as_deref(), id, &device.class).spoken(),
            kind: Kind::Phone,
            fonsos: Vec::new(),
        })
}

/// How a removal stands, as Connected Devices reports it
/// (`callosum.account_removal_watch`), and before its first answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// It was asked for, and there is no answer yet.
    Asking,
    /// `waiting_for_sign_in`: the person signs in on the page, which shows
    /// the same `phrase`. The page's address isn't kept: a page opens once,
    /// in the first browser that asks for it.
    SignIn { phrase: Secret, until_ms: i64 },
    /// `waiting_for_approval`: another device of the person says yes, or it
    /// goes by itself at `removes_at_ms`, which is missing while the account
    /// service holds it back.
    Approval { removes_at_ms: Option<i64> },
    /// `removing`: the account service has the proof.
    Removing,
    /// `removed`.
    Removed {
        /// Whether everything the account had of the device is gone.
        both_gone: bool,
        /// Whether every other device has heard of it.
        delivered: bool,
    },
    /// `refused`: nothing was removed.
    Refused(Reason),
    /// `unknown`: the account service's answer was lost.
    Unknown,
}

impl State {
    /// Whether the removal is still going on.
    pub fn on_way(&self) -> bool {
        matches!(
            self,
            Self::Asking | Self::SignIn { .. } | Self::Approval { .. } | Self::Removing
        )
    }

    /// Whether the dialog closes with this state and says nothing: the person
    /// cancelled it.
    pub fn closes(&self) -> bool {
        matches!(self, Self::Refused(Reason::Cancelled))
    }

    /// What the device's row says meanwhile. Nothing before the account
    /// service has answered, because nothing has begun until then.
    fn row_words(&self) -> Option<&'static str> {
        match self {
            Self::SignIn { .. } => Some("Being removed, sign in in your browser"),
            Self::Approval { .. } => Some("Being removed, waits for your yes"),
            Self::Removing => Some("Being removed"),
            _ => None,
        }
    }
}

/// Why nothing was removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    NotInAccount,
    Expired,
    /// A new page was made for the same device. After the app's own Start
    /// over the app follows the new removal and no longer the replaced one,
    /// so this one was started somewhere else.
    Replaced,
    Declined,
    Cancelled,
    TooMany {
        again_at_ms: Option<i64>,
    },
    Offline,
    /// A reason with no words here, kept as it came.
    Other(String),
}

impl Reason {
    /// The reason Connected Devices calls `name`. `again_at_ms` is when the
    /// person can try again, where the answer says so.
    pub fn named(name: &str, again_at_ms: Option<i64>) -> Self {
        match name {
            "not_in_account" => Self::NotInAccount,
            "expired" => Self::Expired,
            "replaced" => Self::Replaced,
            "declined" => Self::Declined,
            "cancelled" => Self::Cancelled,
            "too_many" => Self::TooMany { again_at_ms },
            "offline" => Self::Offline,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// One removal, from the press that asks for it to the last key changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub device: Device,
    /// Connected Devices' id for it, once it has answered.
    pub id: Option<String>,
    /// How the person signs in on the page, for a new page too.
    pub way: Way,
    pub state: State,
    pub keys: Keys,
    /// When it was removed, by the model's clock.
    pub removed_at_ms: Option<i64>,
}

impl Removal {
    pub fn asked(device: Device, way: Way) -> Self {
        Self {
            device,
            id: None,
            way,
            state: State::Asking,
            keys: Keys::Reading,
            removed_at_ms: None,
        }
    }

    /// Whether the list of keys to change still has something for the person.
    pub fn has_keys_to_change(&self, now_ms: i64) -> bool {
        self.keys_line(now_ms).is_some()
    }

    /// The line at the top of Sign-ins & keys that leads back to the list,
    /// for 30 days and until every row is done.
    pub fn keys_line(&self, now_ms: i64) -> Option<String> {
        let Keys::Rows(rows) = &self.keys else {
            return None;
        };
        let left = rows.iter().filter(|row| !row.done).count();
        let keys = if left == 1 { "key" } else { "keys" };
        (left > 0 && self.removed_at_ms? + KEYS_STAY_MS > now_ms).then(|| {
            format!(
                "{left} {keys} to change after {} was removed",
                self.device.name
            )
        })
    }
}

const KEYS_STAY_MS: i64 = 30 * 86_400_000;

/// The button on the line of Sign-ins & keys, spoken with that line.
pub const SHOW_KEYS: &str = "Show";

/// The ways to sign in on the page, `last` first, the one the person used
/// last in this app. `account` holds the ways the account has; while they
/// aren't known the person picks among all.
pub fn ways(account: Option<&[Way]>, last: Option<Way>) -> Vec<Way> {
    const ALL: [Way; 5] = [
        Way::GitHub,
        Way::Google,
        Way::Apple,
        Way::Passkey,
        Way::Email,
    ];
    let account = account.filter(|ways| !ways.is_empty()).unwrap_or(&ALL);
    let mut ways: Vec<_> = ALL.into_iter().filter(|w| account.contains(w)).collect();
    // The rest keep their order.
    ways.sort_by_key(|way| Some(*way) != last);
    ways
}

/// What the sentence and its menu call a way to sign in.
pub fn way_words(way: Way) -> &'static str {
    match way {
        Way::GitHub => "GitHub",
        Way::Google => "Google",
        Way::Apple => "Apple",
        Way::Passkey => "a passkey",
        Way::Email => "an emailed code",
    }
}

/// The sentence around the menu.
pub const SIGN_IN: (&str, &str) = (
    "You sign in once more with",
    "in your browser, to show that it\u{2019}s you.",
);
/// What a screen reader calls the menu.
pub const WAY_MENU: &str = "How you sign in";

/// The change that asks for a page and starts the removal, for the first
/// press as for Try again and Start over: this device, signing in this way.
pub fn start(fingerprint: &str, way: Way) -> Operation {
    Operation {
        kind: "callosum.account_removal_start",
        target: fingerprint.to_owned(),
        choice: match way {
            Way::GitHub => "github",
            Way::Google => "google",
            Way::Apple => "apple",
            Way::Passkey => "passkey",
            Way::Email => "email",
        }
        .into(),
    }
}

/// The change that ends the removal with this id before the sign-in.
pub fn cancel(removal: &str) -> Operation {
    Operation {
        kind: "callosum.account_removal_cancel",
        target: removal.to_owned(),
        choice: "cancel".into(),
    }
}

/// What a button in the dialog does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Ask for the removal, or for a new page for it.
    Start,
    Cancel,
    /// Close the dialog. A removal on its way goes on.
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    pub act: Act,
    /// The dialog's main button.
    pub strong: bool,
}

const fn button(label: &'static str, act: Act, strong: bool) -> Button {
    Button { label, act, strong }
}

pub const CANCEL: &str = "Cancel";
const CLOSE: Button = button("Close", Act::Close, false);
const DONE: Button = button("Done", Act::Close, true);
const AGAIN: Button = button("Try again", Act::Start, true);

/// The question's buttons, the main one last.
pub const ASK: [Button; 2] = [
    button(CANCEL, Act::Cancel, false),
    button("Continue in your browser", Act::Start, true),
];

/// The question before anything is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub lead: &'static str,
    /// Each heading with its points.
    pub blocks: [(&'static str, Vec<String>); 2],
    /// What removing the person's main computer costs the others.
    pub main: Option<String>,
}

pub fn question(held: &Computers, device: &Device) -> Question {
    let (lead, loses): (_, [&str; 2]) = match device.kind {
        Kind::Computer => (
            "For a computer you lost, sold or gave away.",
            [
                // Cloud backup isn't among them: Backup & Restore keeps a list
                // of its own, and this removal doesn't change it.
                "Use your account: remote builds, GitHub events",
                "Reach your other computers and phones, or be reached by them",
            ],
        ),
        Kind::Phone => (
            "For a phone you lost, sold or gave away.",
            ["Use your account", "Reach your computers"],
        ),
    };
    let mut stays = vec![
        "Its files, and the keys and passwords that were synced to it. You see afterwards \
         which ones to change."
            .to_owned(),
    ];
    if device.kind == Kind::Computer {
        stays.extend(fonsos(&device.fonsos));
    }
    Question {
        title: format!("Remove {} from your account?", device.name),
        lead,
        blocks: [
            (
                "It can\u{2019}t do this any more",
                loses.map(str::to_owned).to_vec(),
            ),
            ("What stays on it", stays),
        ],
        main: hub::is_main(held, &device.fingerprint).then(|| {
            format!(
                "{} is your main computer. Your other computers share no rooms, Fonso moves or \
                 memories until you choose a new one.",
                device.name
            )
        }),
    }
}

/// The point about the Fonsos that live on the computer: up to three by
/// name, of more the first two and how many others.
fn fonsos(names: &[String]) -> Option<String> {
    let who = match names {
        [] => return None,
        [one] => {
            return Some(format!(
                "{one}, who works on that computer and won\u{2019}t show in this app any more."
            ));
        }
        [one, two] => format!("{one} and {two}"),
        [one, two, three] => format!("{one}, {two} and {three}"),
        [one, two, rest @ ..] => format!("{one}, {two} and {} more", rest.len()),
    };
    Some(format!(
        "{who}. They work on that computer and won\u{2019}t show in this app any more."
    ))
}

/// One part of a page, top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Line(String),
    /// The words the browser's page must show, drawn large.
    Compare(Secret),
    /// A line that matters less.
    Quiet(String),
    /// Says that this app can answer, beside the button that shows the
    /// request ([`SHOW_REQUEST`]).
    AnswerHere(&'static str),
    /// A code for whoever helps, drawn small.
    Code(String),
    /// The keys to change ([`Removal::keys`]).
    Keys,
}

/// The button beside [`Part::AnswerHere`].
pub const SHOW_REQUEST: &str = "Show the request";

/// What the dialog shows once the removal was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    pub parts: Vec<Part>,
    /// Left to right, the main one last.
    pub buttons: Vec<Button>,
}

/// The page for how `removal` stands. `can_answer` while this app can answer
/// the request it waits on.
pub fn page(removal: &Removal, can_answer: bool, zone: Zone) -> Page {
    let name = &removal.device.name;
    let line = |words: &str| Part::Line(words.to_owned());
    let (title, parts, buttons) = match &removal.state {
        State::Asking => (
            format!("Remove {name}"),
            vec![line("Asking the account service\u{2026}")],
            vec![button(CANCEL, Act::Cancel, false)],
        ),
        State::SignIn { phrase, until_ms } => (
            "Sign in in your browser".into(),
            vec![
                line(add_here::PAGE_SHOWS),
                Part::Compare(phrase.clone()),
                line(add_here::SHOWS_OTHERS),
                Part::Quiet(format!(
                    "Nothing is removed before you verify it\u{2019}s you there. Good until {}.",
                    clock(*until_ms, zone)
                )),
            ],
            vec![
                button(CANCEL, Act::Cancel, false),
                // The page in the browser is what goes on, not this.
                button("Start over", Act::Start, false),
            ],
        ),
        State::Approval { removes_at_ms } => {
            let by_itself = removes_at_ms.and_then(|at| zone.at(at)).map(|at| {
                Part::Quiet(format!(
                    "Without an answer it\u{2019}s removed by itself on {}.",
                    at.format("%-d %B, %H:%M")
                ))
            });
            (
                "Waiting for your yes".into(),
                std::iter::once(Part::Line(if can_answer {
                    format!(
                        "Your account asks for approval on your devices. Say yes on one of them, \
                         and {name} is removed at once."
                    )
                } else {
                    format!(
                        "Your account asks for approval on another of your devices. Say yes \
                         there, and {name} is removed at once."
                    )
                }))
                .chain(by_itself)
                .chain(can_answer.then_some(Part::AnswerHere("You can answer it here, too.")))
                .collect(),
                vec![CLOSE],
            )
        }
        State::Removing => (format!("Removing {name}\u{2026}"), Vec::new(), vec![CLOSE]),
        State::Removed {
            both_gone: false, ..
        } => (
            format!("{name} is only half removed"),
            vec![line(
                "It can\u{2019}t reach your other devices any more, but it may still use your \
                 account.",
            )],
            vec![button("Done", Act::Close, false), AGAIN],
        ),
        State::Removed {
            delivered: true, ..
        } => (
            format!("{name} is removed"),
            vec![
                line("It can\u{2019}t use your account or reach your other devices any more."),
                Part::Keys,
            ],
            vec![DONE],
        ),
        State::Removed { .. } => (
            format!("{name} is removed from your account"),
            vec![
                line("Devices that are switched off hear of it when they connect again."),
                Part::Keys,
            ],
            vec![DONE],
        ),
        State::Unknown => (
            "The account service didn\u{2019}t answer".into(),
            vec![Part::Line(format!(
                "Look at the list: if {name} still stands there, try again."
            ))],
            vec![CLOSE, AGAIN],
        ),
        State::Refused(reason) => return refused(&removal.device, reason, zone),
    };
    Page {
        title,
        parts,
        buttons,
    }
}

/// What the last page adds once the computer is gone from the account: the
/// computers that were paired here through it stay paired.
pub fn still_paired(held: &Computers, removal: &Removal) -> Option<String> {
    let State::Removed {
        both_gone: true, ..
    } = removal.state
    else {
        return None;
    };
    let device = &removal.device;
    introductions::still_paired(held, &device.fingerprint, &device.name)
}

fn refused(device: &Device, reason: &Reason, zone: Zone) -> Page {
    let name = &device.name;
    let line = |words: &str| vec![Part::Line(words.to_owned())];
    let (parts, button) = match reason {
        Reason::NotInAccount => {
            // It's what the person wanted, so it reads as no refusal.
            let (title, parts) = match device.kind {
                Kind::Computer => (format!("{name} is no longer in your account."), Vec::new()),
                Kind::Phone => (
                    format!("{name} isn\u{2019}t in your account"),
                    line("Unpair it to end its access to this computer."),
                ),
            };
            return Page {
                title,
                parts,
                buttons: vec![DONE],
            };
        }
        Reason::Expired => (line("Nobody signed in in time."), AGAIN),
        Reason::Declined => (line("You said no."), AGAIN),
        Reason::Replaced => {
            // The removal goes on, so the title doesn't say that it failed.
            return Page {
                title: format!("Remove {name}"),
                parts: line(
                    "This removal was started again somewhere else, for example in a \
                     terminal. It goes on there.",
                ),
                buttons: vec![CLOSE],
            };
        }
        // The dialog closes with it ([`State::closes`]).
        Reason::Cancelled => (Vec::new(), CLOSE),
        Reason::TooMany { again_at_ms } => (
            match again_at_ms {
                Some(at) => line(&format!(
                    "There were too many tries. You can try again at {}.",
                    clock(*at, zone)
                )),
                None => line("There were too many tries."),
            },
            CLOSE,
        ),
        Reason::Offline => (line("The account service can\u{2019}t be reached."), AGAIN),
        Reason::Other(code) => (
            vec![
                Part::Line(
                    "The account service gave a reason that this version doesn\u{2019}t know."
                        .into(),
                ),
                Part::Code(code.clone()),
            ],
            CLOSE,
        ),
    };
    Page {
        title: format!("{name} wasn\u{2019}t removed"),
        parts,
        buttons: vec![button],
    }
}

/// What the vault says was synced to the device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keys {
    /// It hasn't answered yet.
    Reading,
    /// It can't say.
    Unanswered,
    Rows(Vec<KeyRow>),
}

/// One key or sign-in that the removed device had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyRow {
    /// Its row in Sign-ins & keys.
    pub id: String,
    pub name: String,
    pub provider: Option<Provider>,
    pub action: KeyAction,
    /// The person said that it's done, on any of their computers.
    pub done: bool,
}

/// The service a key is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    /// Its id in the model catalog, for its logo.
    pub id: String,
    pub name: String,
}

/// What the person does about a key, by the vault's word for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    ChangeKey,
    SignInAgain,
    MakeNewKey,
    /// A word this version doesn't know.
    Other,
}

impl KeyAction {
    pub fn named(name: &str) -> Self {
        match name {
            "change_key" => Self::ChangeKey,
            "sign_in_again" => Self::SignInAgain,
            "make_new_key" => Self::MakeNewKey,
            _ => Self::Other,
        }
    }
}

impl KeyRow {
    /// What the row says to do.
    pub fn words(&self) -> String {
        match (self.action, &self.provider) {
            (KeyAction::MakeNewKey, _) => "Make a new key".into(),
            (KeyAction::SignInAgain, Some(provider)) => {
                format!("Sign out at {}, then sign in again here", provider.name)
            }
            (KeyAction::ChangeKey, Some(provider)) => format!("Change it at {}", provider.name),
            _ => "Change it where you got it from.".into(),
        }
    }
}

pub const KEYS_HEADING: &str = "Change these, because it had them";
pub const OPEN_KEY: &str = "Open";
pub const KEY_DONE: &str = "Done";
/// Said, with a button to the page, when the vault can't name the keys.
pub const KEYS_UNANSWERED: &str = "Change the keys and passwords that you used on it.";
pub const OPEN_SIGN_INS: &str = "Open Sign-ins & keys";

/// What the vault can't know: a key it never shared.
pub fn only_there(name: &str) -> String {
    format!("Keys that were kept only on {name} aren\u{2019}t on this list.")
}

/// How many of `count` rows show, and the words of the button that shows the
/// others. A single row is never left out: its button would take its place.
pub fn rows_shown(count: usize, all: bool) -> (usize, Option<String>) {
    const FIRST: usize = 3;
    if all || count <= FIRST + 1 {
        (count, None)
    } else {
        (FIRST, Some(format!("{} more\u{2026}", count - FIRST)))
    }
}

/// The words of the row's button.
pub fn button_label(state: Option<&State>) -> &'static str {
    if state.is_some_and(State::on_way) {
        SHOW
    } else {
        REMOVE
    }
}

/// Adds the button to the row of the account's computer `id`, with how its
/// removal stands: while it is on its way the row says so, and the row's
/// other buttons are off. A row whose device can't be removed stays as it is.
pub fn into_row(card: &mut Card, held: &Computers, id: &str, state: Option<&State>) {
    if device(held, id).is_none() {
        return;
    }
    let on_way = state.is_some_and(State::on_way);
    if let Some(words) = state.and_then(State::row_words) {
        let listed = held.read.as_ref().and_then(|read| read.as_ref().ok());
        let system = listed
            .and_then(|list| list.devices.iter().find(|d| d.fingerprint == id))
            .map_or_else(String::new, |row| platform(&row.platform));
        card.summary = format!("{system} \u{b7} {words}");
    }
    if let Some(detail) = &mut card.detail {
        for button in &mut detail.buttons {
            button.cap = match button.action {
                super::RowAction::Add => Some(super::actions::ADD_KEY),
                super::RowAction::Remove => Some(KEY),
                super::RowAction::Unpair => None,
            };
            button.enabled = !on_way;
        }
        detail.buttons.push(RowButton {
            label: button_label(state).into(),
            action: super::RowAction::Remove,
            cap: Some(KEY),
            enabled: true,
        });
    }
}

/// What the row of the phone `id` says while its removal is on its way.
pub fn phone_summary(held: &Computers, id: &str, state: Option<&State>) -> Option<String> {
    let words = state?.row_words()?;
    let phone = details(held.inventory.as_ref(), id)?;
    Some(format!("{} \u{b7} {words}", device_kind(phone)))
}

#[cfg(test)]
mod tests;
