use crate::wire::permission_setup::mail::Answer as PermissionAnswer;
use crate::{clock::Zone, times};

use super::{
    AccessLimit, Address, Assignment, Availability, Change, Conflict, Limit, PermissionState,
    Prepared, Refusal, Rule, SignIn, Source, Status, Unreachable, Waiting, WaitingFor,
};

pub const MAIL: &str = "Mail";
pub const ASSIGN_ADDRESS: &str = "Assign an address…";
pub const EMPTY: &str = "No addresses assigned";
pub const SEARCH: &str = "Search addresses";
pub const ADDRESS_LIST: &str = "Addresses";
pub const NO_MATCH: &str = "No address matches";
pub const CONNECT: &str = "Connect a mail account…";
pub const RECEIVING: &str = "Receiving";
pub const COUNTS: &str = "What counts?";
pub const CANCEL: &str = "Cancel";
pub const UNASSIGN: &str = "Unassign…";
pub const VERIFY: &str = "Verify it’s you";
pub const WIDER: &str = "The wider rule counts for mail that arrives after you save.";
pub const UNCERTAIN: &str = "This change may not have been made. Alfonso is checking.";
pub const RESULT_UNKNOWN: &str = "Alfonso doesn’t know whether this change was made.";
pub const CHECK_AGAIN: &str = "Check again";
pub const PREPARING: &str = "Checking the change…";
pub const TRY_AGAIN: &str = "Try again";
pub const READING: &str = "Reading mail…";
pub const READING_ADDRESSES: &str = "Reading addresses…";
pub const ADDRESSES_FAILED: &str = "Some addresses couldn’t be read.";
pub const WAITING_COMMIT: &str = "Waiting for the change…";
pub const ASSIGN: &str = "Assign";
pub const SAVE: &str = "Save";
pub const CONFIRM_UNASSIGN: &str = "Unassign";
pub const UNKNOWN: &str = "This address can’t be checked right now.";
pub const READ_FAILED: &str = "Mail couldn’t be read right now.";
/// While this computer has lost its main one, which has the last word on who
/// gets which mail. Without it, nothing here can be changed.
pub const OFFLINE: &str =
    "This computer can’t reach your main computer. Until it does, mail can’t be changed here.";
pub const DISMISS_GAP: &str = "Dismiss: checks may have missed mail";

pub fn away(name: &str, computer: &str) -> String {
    format!("Mail for {name} is set up in Alfonso on {computer}.")
}

pub fn help(name: &str) -> [String; 7] {
    [
        "This address has to be in To or Cc.".into(),
        "From is what the email says. It doesn’t prove who wrote it.".into(),
        "Alfonso looks at the subject, not at the text.".into(),
        format!("An email can quote older ones. {name} sees those quotes, too."),
        "An email moved into the inbox can count as new. One that’s moved away before Alfonso looks can be missed.".into(),
        "Google doesn’t make every email available.".into(),
        "These rules cover Alfonso’s own mail tools, not a browser, files, commands or servers that you added yourself.".into(),
    ]
}

fn joined<'a>(words: impl IntoIterator<Item = &'a str>, conj: &str) -> String {
    let words: Vec<_> = words.into_iter().collect();
    match words.split_last() {
        None => String::new(),
        Some((last, [])) => (*last).into(),
        Some((last, before)) => format!("{} {conj} {last}", before.join(", ")),
    }
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Gmail => "Gmail",
            Self::AppleMail => "Apple Mail",
        }
    }

    pub fn open(self) -> &'static str {
        match self {
            Self::Gmail => "Open Gmail",
            Self::AppleMail => "Open Mail",
        }
    }
}

impl Rule {
    pub fn sentence(&self, name: &str) -> String {
        let from = joined(self.from.iter().map(String::as_str), "or");
        let subject = self.subject.as_deref();
        let restriction = match (from.is_empty(), subject) {
            (true, None) => "to this address".into(),
            (true, Some(subject)) => format!("to this address with “{subject}” in the subject"),
            (false, None) => format!("from {from}"),
            (false, Some(subject)) => format!("from {from} with “{subject}” in the subject"),
        };
        let other = if from.is_empty() && subject.is_none() {
            ""
        } else {
            " Other mail to this address isn’t passed on."
        };
        format!(
            "When Alfonso finds new mail {restriction}, {name} is told and can read it.{other} Attachments aren’t included."
        )
    }

    pub fn summary(&self) -> String {
        let from = joined(self.from.iter().map(String::as_str), "or");
        match (from.is_empty(), self.subject.as_deref()) {
            (true, None) => "All new mail".into(),
            (true, Some(subject)) => format!("“{subject}” in the subject"),
            (false, None) => format!("From {from}"),
            (false, Some(subject)) => format!("From {from}, “{subject}” in the subject"),
        }
    }
}

pub fn apple_warning(computer: &str) -> String {
    format!("Alfonso looks only while Mail is open on {computer}, so it can miss some.")
}

pub fn other_source(name: &str, here: &str, source: Source, there: &str, moved: bool) -> String {
    let now = if moved { " now" } else { "" };
    let reader = if source == Source::AppleMail {
        "Mail"
    } else {
        "Gmail"
    };
    format!("{name} works on {here}{now}. This mail is only in {reader} on {there}.")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Waiting,
    Stopped,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Action {
    SignIn { credential: String, address: String },
    ReconnectGmail { address: String },
    Open(Source),
    AskAutomation,
    OpenAutomationSettings,
}

impl Action {
    pub fn words(&self) -> &'static str {
        match self {
            Self::SignIn { .. } => "Sign in…",
            Self::ReconnectGmail { .. } => "Connect Gmail again…",
            Self::Open(source) => source.open(),
            Self::AskAutomation => "Turn on…",
            Self::OpenAutomationSettings => "Open System Settings…",
        }
    }
}

pub fn wrong_mailbox(address: &str) -> String {
    format!("That’s another mailbox. Sign in as {address}.")
}

pub struct RowWords {
    pub line: String,
    pub last_checked: Option<String>,
    pub tone: Tone,
    pub action: Option<Action>,
    pub dismiss: bool,
}

#[derive(Clone, Copy)]
pub struct Clock {
    pub now: i64,
    pub zone: Zone,
}

impl Clock {
    fn when(self, time: i64, long: bool) -> Option<String> {
        let at = self.zone.at(time)?;
        let today = self.zone.at(self.now)?;
        let hhmm = at.format("%H:%M");
        Some(
            match times::days_from(today.date_naive(), at.date_naive()) {
                0 if long => format!("today at {hhmm}"),
                0 => hhmm.to_string(),
                -1 => format!("yesterday at {hhmm}"),
                1 => format!("tomorrow at {hhmm}"),
                _ => at.format("%-d %b, %H:%M").to_string(),
            },
        )
    }

    fn date(self, time: i64) -> Option<String> {
        self.zone
            .at(time)
            .map(|at| at.format("%-d %b, %H:%M").to_string())
    }
}

impl Assignment {
    pub fn checked(&self, clock: Clock) -> Option<String> {
        let time = clock.when(self.last_checked?, true)?;
        let more = if self.checks_less_often {
            " Alfonso looks less often when this inbox gets a lot of mail."
        } else {
            ""
        };
        Some(format!("Last checked {time}.{more}"))
    }

    pub fn row(&self, name: &str, limit: &Limit, clock: Clock) -> RowWords {
        self.row_with_permission(name, limit, clock, None)
    }

    pub fn row_with_permission(
        &self,
        name: &str,
        limit: &Limit,
        clock: Clock,
        permission: Option<PermissionAnswer>,
    ) -> RowWords {
        let computer = &self.mailbox.computer.name;
        let address = &self.mailbox.address;
        let source = self.mailbox.source;
        let mut action = None;
        let mut dismiss = false;
        let mut last_checked = self
            .last_checked
            .and_then(|at| clock.when(at, false))
            .map(|at| format!("Last checked {at}"));
        let mut tone = Tone::Waiting;
        let line = match &self.state {
            Status::Ok => {
                tone = Tone::Quiet;
                let summary = self.rule.summary();
                match last_checked.take() {
                    Some(checked) => format!("{summary} · {}", checked.replacen("Last", "last", 1)),
                    None => summary,
                }
            }
            Status::Pending => {
                last_checked = None;
                limit
                    .pending()
                    .unwrap_or_else(|| "Pending confirmation.".into())
            }
            Status::Starting => "Checks haven’t started yet.".into(),
            Status::Unknown => UNKNOWN.into(),
            Status::MailClosed => {
                if source == Source::AppleMail && self.mailbox.computer.here {
                    action = Some(Action::Open(source));
                }
                format!("Mail is closed on {computer}. Open it there and let it fetch new mail.")
            }
            Status::SignInNeeded(how) => {
                tone = Tone::Stopped;
                match how {
                    SignIn::Here { credential } => {
                        action = Some(Action::SignIn {
                            credential: credential.clone(),
                            address: address.clone(),
                        });
                        "Google wants you to sign in again.".into()
                    }
                    SignIn::Copy(on) => {
                        format!("Google wants you to sign in again on {}.", on.name)
                    }
                    SignIn::Removed if source == Source::AppleMail => {
                        if self.mailbox.computer.here {
                            action = Some(Action::Open(source));
                        }
                        format!(
                            "Mail on {computer} no longer offers this address. Check the account in Mail."
                        )
                    }
                    SignIn::Removed => {
                        action = Some(Action::ReconnectGmail {
                            address: address.clone(),
                        });
                        "Gmail isn’t connected any more.".into()
                    }
                }
            }
            Status::LimitReached { resumes } => {
                last_checked = None;
                resumes.and_then(|at| clock.when(at, true)).map_or_else(
                    || "Google’s limit for today is reached.".into(),
                    |at| format!("Google’s limit for today is reached. Alfonso looks again {at}."),
                )
            }
            Status::Unreachable(Unreachable::Asleep) => {
                format!("{computer} is asleep, and Alfonso looks from there. Wake it up.")
            }
            Status::Unreachable(Unreachable::Off) => {
                format!("{computer} is off, and Alfonso looks from there. Turn it on.")
            }
            Status::Unreachable(Unreachable::Unknown) => {
                format!("Alfonso can’t reach {computer} to check mail.")
            }
            Status::Missed(gap) => {
                dismiss = true;
                last_checked = None;
                if source == Source::Gmail || self.mailbox.computer.here {
                    action = Some(Action::Open(source));
                }
                gap.span
                    .and_then(|(from, to)| Some((clock.date(from)?, clock.date(to)?)))
                    .map_or_else(
                        || "Checks may have missed mail.".into(),
                        |(from, to)| format!("Checks may have missed mail from {from} to {to}."),
                    )
            }
            Status::FonsoElsewhere(works) => {
                last_checked = None;
                other_source(name, &works.name, source, computer, true)
            }
            Status::PermissionMissing(state) => {
                tone = Tone::Stopped;
                if self.mailbox.computer.here {
                    let (words, next) = permission_words(*state, permission);
                    action = next;
                    if permission == Some(PermissionAnswer::Granted) {
                        tone = Tone::Waiting;
                    }
                    words.into()
                } else {
                    format!(
                        "macOS on {computer} hasn’t allowed its mail to be read yet. Turn it on in Alfonso there."
                    )
                }
            }
            Status::TooOld => {
                format!("Update CortexKit on {computer} to get mail to this address.")
            }
            Status::ClockWrong => {
                format!("The clock on {computer} is wrong. Set it right to get this mail.")
            }
        };
        RowWords {
            line,
            last_checked,
            tone,
            action,
            dismiss,
        }
    }
}

fn permission_words(
    state: Option<PermissionState>,
    answer: Option<PermissionAnswer>,
) -> (&'static str, Option<Action>) {
    let denied = (
        "macOS doesn’t allow it. Turn on Mail under Browser and Computer Use in System Settings → Privacy & Security → Automation.",
        Some(Action::OpenAutomationSettings),
    );
    match answer {
        Some(PermissionAnswer::Denied) => denied,
        Some(PermissionAnswer::Granted) => ("Checks haven’t started yet.", None),
        Some(PermissionAnswer::MailClosed) => (
            "Open Mail first, then turn it on.",
            Some(Action::Open(Source::AppleMail)),
        ),
        Some(PermissionAnswer::Unsupported) => {
            ("Update Browser and Computer Use to turn this on.", None)
        }
        Some(PermissionAnswer::Failed) => (
            "macOS couldn’t be asked. Try again.",
            Some(Action::AskAutomation),
        ),
        None if state == Some(PermissionState::Denied) => denied,
        None | Some(PermissionAnswer::NotRequested) => (
            "macOS hasn’t allowed this computer’s mail to be read yet.",
            Some(Action::AskAutomation),
        ),
    }
}

pub const PICKER_PERMISSION_UNAVAILABLE: &str =
    "Update Browser and Computer Use to use Apple Mail.";

pub fn picker_permission(answer: PermissionAnswer) -> Option<(&'static str, &'static str, Action)> {
    match answer {
        PermissionAnswer::NotRequested | PermissionAnswer::Failed => Some((
            "Turn on Apple Mail…",
            "macOS asks whether its mail may be read.",
            Action::AskAutomation,
        )),
        PermissionAnswer::Denied => Some((
            "Open System Settings…",
            "Turn on Mail under Browser and Computer Use, in Privacy & Security → Automation.",
            Action::OpenAutomationSettings,
        )),
        PermissionAnswer::MailClosed => Some((
            "Open Mail…",
            "Apple Mail can be read while it’s open.",
            Action::Open(Source::AppleMail),
        )),
        PermissionAnswer::Unsupported | PermissionAnswer::Granted => None,
    }
}

pub fn picker_permission_reply(answer: PermissionAnswer) -> Option<&'static str> {
    match answer {
        PermissionAnswer::Granted => None,
        PermissionAnswer::NotRequested => {
            Some("Choose Allow in macOS’s question, then assign the address.")
        }
        other => Some(permission_words(None, Some(other)).0),
    }
}

impl Limit {
    pub fn blocks_tools(&self) -> bool {
        self.active || !self.waiting.is_empty()
    }

    pub fn ability_words(&self) -> Option<String> {
        if self.active {
            return Some("Only assigned mail.".into());
        }
        let names = joined(
            self.waiting.iter().map(|one| one.computer.name.as_str()),
            "and",
        );
        match self.waiting.len() {
            0 => None,
            1 => Some(format!("Allowed. {names} hasn’t confirmed it yet.")),
            _ => Some(format!("Allowed. {names} haven’t confirmed it yet.")),
        }
    }

    fn first(&self) -> Option<(WaitingFor, String, bool)> {
        let priority = |reason| match reason {
            WaitingFor::Update => 0,
            WaitingFor::Off | WaitingFor::Unreachable => 1,
            WaitingFor::Confirmation => 2,
        };
        let kind = self.waiting.iter().map(|one| one.for_what).min()?;
        let group: Vec<_> = self
            .waiting
            .iter()
            .filter(|one| priority(one.for_what) == priority(kind))
            .collect();
        let kind = group.iter().map(|one| one.for_what).max()?;
        let names: Vec<_> = group
            .into_iter()
            .map(|Waiting { computer, .. }| computer.name.as_str())
            .collect();
        Some((kind, joined(names.iter().copied(), "and"), names.len() > 1))
    }

    pub fn banner(&self, name: &str) -> Option<String> {
        let (kind, computers, many) = self.first()?;
        let be = if many { "are" } else { "is" };
        let they = if many { "they confirm" } else { "it confirms" };
        let first = match kind {
            WaitingFor::Off => format!("{computers} {be} off."),
            WaitingFor::Unreachable => format!("Alfonso can’t reach {computers}."),
            WaitingFor::Update => format!("CortexKit on {computers} needs an update."),
            WaitingFor::Confirmation => {
                let has = if many { "haven’t" } else { "hasn’t" };
                format!("{computers} {has} confirmed the limit yet.")
            }
        };
        Some(format!(
            "{first} Until {they} the limit, {name} could still read whole mailboxes there."
        ))
    }

    pub fn pending(&self) -> Option<String> {
        let (kind, computers, many) = self.first()?;
        let verb = if many { "confirm" } else { "confirms" };
        Some(match kind {
            WaitingFor::Off | WaitingFor::Unreachable => {
                format!("Pending. Turn on {computers} to finish.")
            }
            WaitingFor::Update => format!("Pending. Update CortexKit on {computers} to finish."),
            WaitingFor::Confirmation => format!("Pending. {computers} {verb} it in a moment."),
        })
    }
}

pub struct PickerWords {
    pub end: Option<String>,
    pub reason: Option<String>,
    pub owner: Option<String>,
    pub assigned: bool,
    pub disabled: bool,
}

impl Address {
    pub fn picker(&self, agent: &str, name: &str, here: &str) -> PickerWords {
        let assigned = self
            .owner
            .as_ref()
            .is_some_and(|owner| owner.agent.id == agent);
        let computer = &self.mailbox.computer.name;
        let source = self.mailbox.source;
        let elsewhere = self.availability == Availability::Elsewhere || !self.mailbox.computer.here;
        let (end, reason) = if self.availability == Availability::UseGmail {
            (Some("Use Gmail instead".into()), None)
        } else if elsewhere {
            (
                Some(computer.clone()),
                Some(other_source(name, here, source, computer, false)),
            )
        } else {
            (
                match &self.availability {
                    Availability::Available if assigned => Some("Assigned".into()),
                    Availability::Available => self
                        .owner
                        .as_ref()
                        .map(|owner| owner.agent.name.clone())
                        .or_else(|| (source == Source::AppleMail).then(|| computer.clone())),
                    Availability::Twice { .. } => Some(format!("Twice on {computer}")),
                    Availability::MailClosed => Some(format!("Mail is closed on {computer}")),
                    Availability::NotReadable => Some("Can’t read this address".into()),
                    Availability::Unreachable => Some(format!("Can’t reach {computer}")),
                    Availability::TooOld => Some(format!("Update CortexKit on {computer}")),
                    Availability::NotYet => Some("Comes with a later version".into()),
                    Availability::Unknown => Some("Can’t check this address".into()),
                    Availability::Elsewhere | Availability::UseGmail => unreachable!(),
                },
                None,
            )
        };
        PickerWords {
            end,
            reason,
            owner: self
                .owner
                .as_ref()
                .filter(|_| !assigned && !elsewhere && self.availability == Availability::Available)
                .map(|owner| owner.agent.id.clone()),
            assigned,
            disabled: !self.selectable(agent),
        }
    }

    pub fn twice(&self) -> Option<(String, &'static str)> {
        let Availability::Twice { accounts } = &self.availability else {
            return None;
        };
        let computer = &self.mailbox.computer.name;
        let name = accounts
            .first()
            .filter(|name| accounts.iter().all(|one| one == *name));
        let line = match (name, accounts.len()) {
            (Some(name), 2) => {
                format!("Mail on {computer} has two accounts named “{name}” with this address.")
            }
            (Some(name), count) => {
                format!("Mail on {computer} has {count} accounts named “{name}” with this address.")
            }
            (None, _) => format!("Mail on {computer} has more than one account with this address."),
        };
        Some((
            line,
            "Give one of them another name in Mail, then pick it here.",
        ))
    }
}

impl super::Addresses {
    pub fn incomplete_words(&self) -> Option<String> {
        (!self.incomplete.is_empty()).then(|| {
            let names = joined(
                self.incomplete
                    .iter()
                    .map(|computer| computer.name.as_str()),
                "and",
            );
            format!("Alfonso couldn’t check addresses on {names}.")
        })
    }
}

impl Prepared {
    pub fn button(&self, name: &str) -> String {
        match &self.request.change {
            Change::Assign { .. } if self.limit.is_some() => "Limit access and assign".into(),
            Change::Assign { .. } => ASSIGN.into(),
            Change::Move { .. } => format!("Move to {name}"),
            Change::Rules { .. } => SAVE.into(),
            Change::Unassign { .. } => CONFIRM_UNASSIGN.into(),
            Change::LiftLimit => ALLOW_ALL_MAIL.into(),
        }
    }

    pub fn moving(&self) -> Option<(&str, String)> {
        if !matches!(self.request.change, Change::Move { .. }) {
            return None;
        }
        let owner = &self.previous_owner.as_ref()?.agent;
        let name = &owner.name;
        Some((
            &owner.id,
            format!(
                "{name} gets this mail today. When you move the address, {name} no longer gets or opens it. What’s already in {name}’s chats stays there."
            ),
        ))
    }

    pub fn wider_scope(&self) -> impl Iterator<Item = String> {
        let computers = joined(
            self.affected_computers
                .iter()
                .filter(|on| {
                    self.mailbox
                        .as_ref()
                        .is_some_and(|mailbox| on.id != mailbox.computer.id)
                })
                .map(|on| on.name.as_str()),
            "and",
        );
        let sources = joined(
            self.affected_sources
                .iter()
                .copied()
                .filter(|source| {
                    self.mailbox
                        .as_ref()
                        .is_some_and(|mailbox| *source != mailbox.source)
                        && self
                            .limit
                            .as_ref()
                            .is_none_or(|limit| !limit.to.contains(source))
                })
                .map(Source::name),
            "and",
        );
        [
            (!computers.is_empty()).then(|| format!("This also changes access on {computers}.")),
            (!sources.is_empty()).then(|| format!("This also changes access in {sources}.")),
        ]
        .into_iter()
        .flatten()
    }
}

impl AccessLimit {
    pub fn words(&self, name: &str) -> (String, String) {
        let tools = joined(self.to.iter().map(|source| source.name()), "and");
        let first =
            format!("This limits {name}’s {tools} tools to assigned mail, in every account.");
        let second = format!(
            "It doesn’t limit a browser, files, commands or servers that you added yourself. Mail already in {name}’s chats stays there."
        );
        (first, second)
    }

    pub fn starts(&self, clock: Clock) -> Option<String> {
        self.from_ms
            .and_then(|ms| clock.when(ms, true))
            .map(|at| format!("The limit starts {at}."))
    }
}

pub fn unassign_title(address: &str) -> String {
    format!("Unassign {address}?")
}

pub fn unassign_words(name: &str) -> String {
    format!(
        "{name} no longer gets or opens mail to it. What’s already in {name}’s chats stays. Access to the whole mailbox doesn’t come back by itself."
    )
}

pub const ALLOW_ALL_MAIL: &str = "Allow all mail";

pub fn lift_assigned_words(name: &str, addresses: &[String]) -> (String, &'static str) {
    match addresses {
        [] => (
            format!("{name} still gets assigned mail."),
            "Unassign the addresses first.",
        ),
        [one] => (
            format!("{name} still gets mail to {one}."),
            "Unassign it first.",
        ),
        many => {
            let addresses = joined(many.iter().map(String::as_str), "and");
            (
                format!("{name} still gets mail to {addresses}."),
                "Unassign them first.",
            )
        }
    }
}

impl Conflict {
    pub fn words(self) -> &'static str {
        match self {
            Self::AddressChanged => "This address changed while you were editing.",
            Self::AssignmentChanged => "This assignment changed while you were editing.",
            Self::Ended => "This assignment ended while you were editing.",
        }
    }
}

impl Refusal {
    pub fn words(&self) -> String {
        match self {
            Self::AddressTaken { owner } => format!("{owner} has this address now."),
            Self::AssignmentsPresent(_) => "Unassign the mail addresses first.".into(),
            Self::NotRestricted => "Mail is no longer limited.".into(),
            Self::Changed => "Something changed. Check it before trying again.".into(),
            Self::Expired => "This review ended. Check the change again.".into(),
            Self::NotVerified => "You weren’t verified. Nothing changed.".into(),
            Self::Offline => OFFLINE.into(),
            Self::TooMany(max) => format!("At most {max} addresses."),
            Self::NotAnAddress => "From has an address that wasn’t accepted.".into(),
            Self::SubjectTooLong(max) => format!("At most {max} characters."),
            Self::Unreachable(on) => format!("Alfonso can’t reach {}.", on.name),
            Self::TooOld(on) => format!(
                "Update CortexKit on {} to make this change. If you no longer have it, remove it under Computers.",
                on.name
            ),
            Self::Other => "The change couldn’t be made.".into(),
        }
    }
}
