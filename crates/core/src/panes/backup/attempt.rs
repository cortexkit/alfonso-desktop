//! What the app knows of turning on backup on one computer: the `setup` its
//! Backup and Restore (engram) last showed, and the person's own attempt to
//! change it.
//!
//! The state shown is always one engram gave, on the overview, on a notice
//! of its watch or in an answer: the app never decides by itself that backup
//! is on. The attempt adds what engram can't know:
//!
//! - **The key** engram tells attempts apart by. It is made at the press and
//!   kept until engram shows that attempt ended, so a second press after a
//!   lost answer is the same attempt and can't start another. Another limit,
//!   or using the account's backups instead, is another attempt.
//! - **A call that is out.** While one is, no button of the card acts.
//! - **A lost answer.** Nothing is sent again. The overview is read once, and
//!   the state it shows counts.
//! - **The computers that disagreed.** engram doesn't say which computer an
//!   attempt failed with. The press names one, so the app can name another
//!   next time.
//! - **The last list of computers.** engram leaves it out for a moment after an
//!   attempt. The last one stays on the page until the new one is there, and
//!   meanwhile no button may name a computer from it.
//!
//! Every window reads the same [`Standing`], so they all show one attempt.

use std::time::{Duration, Instant};

use super::Tone;
use super::setup::{
    Button, ComputerState, Known, PairedComputer, Reason, Setup, Start, State, helper, named,
};
use crate::gate::Operation;
use crate::wire::backup::{self as wire, Failure, Overview, Request, State as OverviewState};
use crate::wire::recognition::Page;

/// A lost answer is being settled by reading the overview.
pub const CHECKING: &str = "Checking whether it started…";
const DID_NOT_WORK: &str = "It didn’t work. Try again in a minute.";

/// After a "no" on a computer whose backup entry is shared, engram answers
/// another press at once with "declined" for this long without asking.
pub const DECLINE_PAUSE: Duration = Duration::from_secs(30);

/// What a press of one of the card's buttons sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    Start(Start),
    Cancel,
}

impl Press {
    /// What the press authorises at the input gate, on `computer`
    /// ([`wire::THIS_COMPUTER`] or a paired one's fingerprint).
    pub fn operation(self, computer: &str) -> Operation {
        match self {
            Self::Start(start) => wire::setup_start_operation(start, computer),
            Self::Cancel => wire::setup_cancel_operation(computer),
        }
    }
}

/// One call, as it went out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub press: Press,
    key: Option<String>,
    /// Tells this call's answer from an earlier one's.
    number: u64,
}

impl Call {
    pub fn request(&self) -> Request {
        match (&self.press, self.key.as_deref()) {
            (Press::Start(start), key) => {
                wire::setup_start(start.clone(), key.expect("an attempt has its key"))
            }
            (Press::Cancel, key) => wire::setup_cancel(key),
        }
    }
}

/// Which read of the overview an answer owes, by its call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Out {
    call: Call,
    /// Its answer was lost: the overview is being read.
    checking: bool,
    /// engram showed the attempt's own key while its call was out, so that
    /// state is at least as new as the call's own answer.
    noticed: bool,
}

/// Why the last press changed nothing, for the line under the buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Refused {
    /// The computer that would share its backups doesn't answer, by name
    /// when there is just one.
    Away(Option<String>),
    Busy,
    LocalOnly,
    ThisCopy,
    Other,
}

/// How turning on backup stands on one computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    setup: Option<Setup>,
    /// What the last press started, and its key, until engram shows it
    /// ended.
    kept: Option<(Start, String)>,
    out: Option<Out>,
    refused: Option<Refused>,
    /// The running setup has asked the person to confirm: from then on
    /// there is little left that a cancel could stop.
    asked: bool,
    /// engram showed backup off and then on while this app looked.
    turned_on: bool,
    /// The computers an attempt of this app ended with in
    /// [`Reason::ComputersDisagree`], by id, the one asked longest ago first.
    /// Forgotten once this computer is in the backup again, or was out of it
    /// for another reason.
    disagreed: Vec<String>,
    /// The list of computers engram last gave.
    list: Option<Vec<PairedComputer>>,
    /// The setup shown has [`Self::list`] in place of one engram left out.
    old_list: bool,
    /// On the monotonic clock, when the `copied` + `declined` state shown now
    /// was given. Kept across notices of that same state so a repeated
    /// notice doesn't start the 30 seconds over.
    declined_at: Option<Instant>,
    /// The key of the attempt whose [`could_not_ask`] was put away. engram
    /// gives the same reason with every notice until the next attempt.
    put_away: Option<String>,
    calls: u64,
}

fn running(state: State) -> bool {
    matches!(state, State::SettingUp | State::WaitingForPerson)
}

/// Whether the attempt `setup` shows ended because the computer it is about
/// couldn't ask its person to verify it's them. A computer asks that itself
/// only before the account's first backup, and before a backup of its own
/// after it was copied. To join, it is the computer asked for the keys that
/// couldn't.
fn could_not_ask(setup: &Setup) -> bool {
    setup.reason == Some(Reason::NobodyCanConfirm)
        && matches!(setup.state, State::Off | State::Copied)
}

impl Standing {
    /// What engram last said, as a scene shows it.
    pub fn seeded(setup: Setup, asked: bool) -> Self {
        Self {
            turned_on: setup.state == State::On,
            setup: Some(setup),
            asked,
            ..Self::default()
        }
    }

    /// The state to show; none from an engram that can't turn on backup.
    pub fn setup(&self) -> Option<&Setup> {
        self.setup.as_ref()
    }

    /// The state to show while backup isn't on yet.
    pub fn unfinished(&self) -> Option<&Setup> {
        self.setup().filter(|setup| setup.state != State::On)
    }

    pub fn asked(&self) -> bool {
        self.asked
    }

    /// Whether the state shown says that the computer it is about couldn't
    /// ask "Verify it's you" for the last attempt.
    pub fn could_not_ask(&self) -> bool {
        self.setup().is_some_and(could_not_ask)
    }

    /// Stops saying so, once that computer can ask: the card is as before
    /// that attempt. True when it was said.
    pub fn put_away_could_not_ask(&mut self) -> bool {
        let Some(setup) = self.setup.as_mut().filter(|setup| could_not_ask(setup)) else {
            return false;
        };
        setup.reason = None;
        self.put_away.clone_from(&setup.request_key);
        true
    }

    /// What the card needs beside the setup.
    pub fn known(&self) -> Known<'_> {
        self.known_at(Instant::now())
    }

    /// [`Self::known`] at `now` on the clock [`Self::declined_at`] is kept on.
    pub fn known_at(&self, now: Instant) -> Known<'_> {
        Known {
            local_key: Default::default(),
            asked_person: self.asked,
            disagreed: &self.disagreed,
            asking: self.kept.as_ref().and_then(|(start, _)| match start {
                Start::Join { computer } => Some(computer.as_str()),
                Start::TurnOn { .. } | Start::Own => None,
            }),
            prompt: None,
            decline_paused: self.decline_pause_left(now).is_some(),
        }
    }

    /// The `Instant` at which the button that rests off after a "no" comes
    /// back, or none while no such pause is kept. For one wake at its end.
    pub fn decline_pause_until(&self) -> Option<Instant> {
        self.declined_at.map(|at| at + DECLINE_PAUSE)
    }

    /// How long the button still rests off after a "no", or none once the
    /// 30 seconds have passed.
    pub fn decline_pause_left(&self, now: Instant) -> Option<Duration> {
        let until = self.decline_pause_until()?;
        let left = until.saturating_duration_since(now);
        (!left.is_zero()).then_some(left)
    }

    /// The computer a press asks for the keys, by id. None while no computer
    /// is ready, or while engram's own list isn't there yet.
    pub fn helper(&self) -> Option<&str> {
        if self.old_list {
            return None;
        }
        let helper = helper(self.setup.as_ref()?, self.known())?;
        Some(&helper.computer.id)
    }

    /// Whether the card's buttons act: no call of the person's is out, and
    /// no 30-second pause after a "no" is still running.
    pub fn can_press(&self) -> bool {
        self.can_press_at(Instant::now())
    }

    /// [`Self::can_press`] on the caller's clock.
    pub fn can_press_at(&self, now: Instant) -> bool {
        self.out.is_none() && self.decline_pause_left(now).is_none()
    }

    /// A request to turn backup on is waiting for its answer.
    pub fn starting_backup(&self) -> bool {
        self.out.as_ref().is_some_and(|out| {
            !out.checking && matches!(out.call.press, Press::Start(Start::TurnOn { .. }))
        })
    }

    /// This app saw engram show backup off and then on.
    pub fn turned_on(&self) -> bool {
        self.turned_on
    }

    /// Whether the overview's own line gives way to "Backup is on. The first
    /// backup is running.": this app saw it turned on, and no backup is done
    /// or in trouble yet.
    pub fn first_backup(&self, overview: &Overview) -> bool {
        self.turned_on
            && overview.last_backup_at.is_none()
            && overview.paused.is_none()
            && !matches!(
                overview.state,
                OverviewState::Failing | OverviewState::OutOfCredit | OverviewState::Paused
            )
    }

    /// A press of the card. Gives the call to send, once, or nothing while
    /// another is out or the pause after a "no" still runs. `new_key` makes
    /// a key for a new attempt.
    pub fn press(&mut self, press: Press, new_key: impl FnOnce() -> String) -> Option<Call> {
        self.press_at(press, Instant::now(), new_key)
    }

    /// [`Self::press`] on the caller's monotonic clock `now`.
    pub fn press_at(
        &mut self,
        press: Press,
        now: Instant,
        new_key: impl FnOnce() -> String,
    ) -> Option<Call> {
        if !self.can_press_at(now) {
            return None;
        }
        let key = match &press {
            Press::Start(start) => {
                self.declined_at = None;
                let key = match self.kept.take() {
                    Some((kept, key)) if kept == *start => key,
                    _ => new_key(),
                };
                self.kept = Some((start.clone(), key.clone()));
                Some(key)
            }
            // A setup with another key was started elsewhere, or before this
            // app opened. The person may stop it, so the call names none.
            Press::Cancel => {
                let shown = self
                    .setup
                    .as_ref()
                    .and_then(|setup| setup.request_key.as_ref());
                self.kept
                    .as_ref()
                    .map(|(_, key)| key)
                    .filter(|key| Some(*key) == shown)
                    .cloned()
            }
        };
        self.calls += 1;
        let call = Call {
            press,
            key,
            number: self.calls,
        };
        self.refused = None;
        self.out = Some(Out {
            call: call.clone(),
            checking: false,
            noticed: false,
        });
        Some(call)
    }

    /// The overview or its watch showed `setup`; true when what a window
    /// draws changed.
    pub fn notice(&mut self, setup: Option<Setup>) -> bool {
        self.notice_at(setup, Instant::now())
    }

    /// [`Self::notice`] on the caller's monotonic clock `now`.
    pub fn notice_at(&mut self, setup: Option<Setup>, now: Instant) -> bool {
        let before = self.clone();
        match setup {
            Some(setup) => self.take_at(setup, now),
            None => {
                self.setup = None;
                self.list = None;
                self.old_list = false;
                self.declined_at = None;
            }
        }
        *self != before
    }

    /// `call` answered. Gives the read of the overview it owes: after a lost
    /// answer, and after a refusal that says the app asked wrongly.
    pub fn answered(&mut self, call: &Call, result: Result<Setup, Failure>) -> Option<Read> {
        self.answered_at(call, result, Instant::now())
    }

    /// [`Self::answered`] on the caller's monotonic clock `now`.
    pub fn answered_at(
        &mut self,
        call: &Call,
        result: Result<Setup, Failure>,
        now: Instant,
    ) -> Option<Read> {
        let out = self
            .out
            .take_if(|out| !out.checking && out.call.number == call.number)?;
        let read = Some(Read(call.number));
        let failure = match result {
            Ok(setup) => {
                if !out.noticed {
                    self.take_at(setup, now);
                }
                return None;
            }
            Err(failure) => failure,
        };
        if failure.may_have_landed() {
            if out.noticed {
                return None;
            }
            self.out = Some(Out {
                checking: true,
                ..out
            });
            return read;
        }
        match failure.code() {
            Some("already_running" | "too_late") => {
                if let Some(setup) = wire::refused_setup(&failure) {
                    self.take_at(setup, now);
                    return None;
                }
                self.refused = Some(Refused::Other);
                read
            }
            Some(code @ ("invalid_request" | "request_key_reused" | "not_ready")) => {
                log_line!("backup: engram took this app's setup call as wrong: {code}");
                self.kept = None;
                self.refused = Some(Refused::Other);
                read
            }
            code => {
                self.refused = Some(match code {
                    Some("computer_away") => Refused::Away(self.only_computer()),
                    Some("busy") => Refused::Busy,
                    Some("local_only_enrollment") => Refused::LocalOnly,
                    Some("operator_carrier_required") => Refused::ThisCopy,
                    _ => Refused::Other,
                });
                None
            }
        }
    }

    /// The read `read` of the overview answered with its `setup`, or failed.
    pub fn read(&mut self, read: Read, result: Result<Option<Setup>, Failure>) {
        self.read_at(read, result, Instant::now());
    }

    /// [`Self::read`] on the caller's monotonic clock `now`.
    pub fn read_at(&mut self, read: Read, result: Result<Option<Setup>, Failure>, now: Instant) {
        let settles = |out: &mut Out| out.checking && out.call.number == read.0;
        match result {
            Ok(setup) => {
                self.notice_at(setup, now);
                self.out.take_if(settles);
            }
            // It can't be told whether anything started. The button is back,
            // and a press carries the same key, so it can't start twice.
            Err(_) => {
                if self.out.take_if(settles).is_some() {
                    self.refused = Some(Refused::Other);
                }
            }
        }
    }

    /// Puts `setup` in place of the one shown, and lets it end what it ends.
    fn take_at(&mut self, mut setup: Setup, now: Instant) {
        let was_declined = self
            .setup
            .as_ref()
            .is_some_and(|was| was.state == State::Copied && was.reason == Some(Reason::Declined));
        self.keep_list(&mut setup);
        if could_not_ask(&setup) && self.put_away.is_some() && self.put_away == setup.request_key {
            setup.reason = None;
        }
        let was = self.setup.as_ref();
        let runs = running(setup.state);
        self.turned_on = setup.state == State::On
            && (self.turned_on || was.is_some_and(|was| was.state != State::On));
        self.asked = setup.state == State::WaitingForPerson
            || self.asked
                && setup.state == State::SettingUp
                && was.is_some_and(|was| was.request_key == setup.request_key);
        // What a refusal said is about the state it was said in.
        if was.is_none_or(|was| (was.state, was.reason) != (setup.state, setup.reason)) {
            self.refused = None;
        }
        let ours = self.kept.is_some()
            && self.kept.as_ref().map(|(_, key)| key) == setup.request_key.as_ref();
        if ours
            && !runs
            && setup.reason == Some(Reason::ComputersDisagree)
            && let Some((Start::Join { computer }, _)) = &self.kept
        {
            let computer = computer.clone();
            self.disagreed.retain(|id| *id != computer);
            self.disagreed.push(computer);
        }
        // An attempt that runs, or a state this app doesn't know, says nothing
        // about what comes after it.
        if !runs && !setup.state.returns() && setup.state != State::Unknown {
            self.disagreed.clear();
        }
        let mut settled = false;
        if let Some(out) = &mut self.out {
            let shown = match out.call.press {
                Press::Start(_) => ours || setup.state == State::On,
                Press::Cancel => !runs && setup.state != State::Unknown,
            };
            out.noticed |= shown && matches!(out.call.press, Press::Start(_));
            settled = shown && out.checking;
        }
        if settled {
            self.out = None;
        }
        let ended = match setup.state {
            State::On => true,
            State::Unknown => false,
            _ if runs => !ours && setup.request_key.is_some() && self.out.is_none(),
            _ => ours,
        };
        if ended {
            self.kept = None;
        }
        if setup.state == State::Copied && setup.reason == Some(Reason::Declined) {
            if !was_declined || self.declined_at.is_none() {
                self.declined_at = Some(now);
            }
        } else {
            self.declined_at = None;
        }
        self.setup = Some(setup);
    }

    /// Keeps the list of computers `setup` brings, and puts the last one into
    /// a `setup` that should have one and came without.
    fn keep_list(&mut self, setup: &mut Setup) {
        self.old_list = false;
        if setup.state == State::On || setup.alone {
            self.list = None;
        } else if setup.computers.is_some() {
            self.list.clone_from(&setup.computers);
        } else if self.list.is_some()
            && (setup.state.returns() || setup.state == State::NeedsApproval)
        {
            setup.computers.clone_from(&self.list);
            self.old_list = true;
        }
    }

    /// The name of the account's one other computer, when there is just one.
    fn only_computer(&self) -> Option<String> {
        match self.setup.as_ref()?.computers.as_deref()? {
            [only] if only.state != ComputerState::Unavailable => {
                named(only.name.as_deref()).map(str::to_owned)
            }
            _ => None,
        }
    }

    /// The words of `button`, which say what its call does while it is out.
    pub fn label(&self, button: Button) -> String {
        let doing = self.out.as_ref().and_then(|out| match &out.call.press {
            Press::Start(_) if out.checking => None,
            Press::Start(Start::TurnOn { .. }) => {
                matches!(button, Button::TurnOn | Button::TryAgain).then_some("Turning on…")
            }
            Press::Start(Start::Join { .. }) => {
                matches!(button, Button::UseBackups | Button::AskAgain).then_some("Asking…")
            }
            Press::Start(Start::Own) => matches!(button, Button::OwnBackup).then_some("Asking…"),
            Press::Cancel => (button == Button::Cancel).then_some("Cancelling…"),
        });
        doing.map_or_else(|| button.label(), str::to_owned)
    }

    /// The quiet line under the buttons: a lost answer being settled, or why
    /// the last press changed nothing. `name` is the computer the card is
    /// about, unless that is this one.
    pub fn line(&self, name: Option<&str>) -> Option<(String, Tone)> {
        if let Some(out) = &self.out {
            return (out.checking && out.call.press != Press::Cancel)
                .then(|| (CHECKING.to_owned(), Tone::Quiet));
        }
        let words = match self.refused.as_ref()? {
            Refused::Away(Some(other)) => {
                format!("{other} isn’t answering right now. Nothing changed.")
            }
            Refused::Away(None) => {
                "None of your other computers is answering right now. Nothing changed.".into()
            }
            Refused::Busy => format!(
                "A restore is running on {}. Try again when it’s done.",
                name.unwrap_or("this computer")
            ),
            Refused::LocalOnly => format!(
                "{} already has a backup of its own, without the cloud. It can’t be turned on here yet.",
                name.unwrap_or("This computer")
            ),
            // The app's page for a copy Subconscious doesn't recognise says
            // the same.
            Refused::ThisCopy => Page::Installed.line().into(),
            Refused::Other => DID_NOT_WORK.into(),
        };
        Some((words, Tone::Quiet))
    }
}
