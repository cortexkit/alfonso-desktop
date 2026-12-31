//! Pairing this computer with another computer of the account, in that
//! computer's row: what the row says at each step of Callosum's pairing,
//! the buttons it offers, and the operation each press asks the input gate
//! for. The pairing itself, and Callosum's contract for it, are in
//! `wire::pairing`.
//!
//! Both people start it, each on their own computer. The two computers then
//! show one six-digit code, each person says on their own computer whether
//! the codes are the same, and this computer may ask the person to confirm
//! with the system's own prompt. "They match" takes one press: the prompt
//! that follows is the second look.

use crate::gate::Operation;
use crate::phrases::and_list;
use crate::wire::Op;
use crate::wire::computers::{AutomaticShare, Candidate, Device};
use crate::wire::pairing::{ALREADY_PAIRED, AlsoPair, OldDevice, Pairing, Session, Step};

use super::{introductions::Confirmation, offline, platform, remote::countdown, together::Along};
use crate::clock::Zone;
use crate::model::last_activity;

/// What a button in the pairing strip, or its key, asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open a pairing window with the row's computer.
    Pair,
    /// Say the two codes are the same.
    Match,
    /// Say the two codes differ.
    Mismatch,
    /// End the pairing window early.
    Cancel,
    /// Put away the notice that nothing was paired.
    Close,
    /// Go to the row of the paired computer that has the same computer ID.
    ShowOld,
}

impl Action {
    /// The pane key that does the same as the button, shown beside it.
    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::Pair => Some("p"),
            Self::Match => Some("m"),
            Self::Mismatch => Some("n"),
            Self::Cancel => Some("c"),
            Self::Close | Self::ShowOld => None,
        }
    }

    /// The action a pane key names, if it names one.
    pub fn of_key(key: &str) -> Option<Self> {
        [Self::Pair, Self::Match, Self::Mismatch, Self::Cancel]
            .into_iter()
            .find(|action| action.key() == Some(key))
    }
}

/// A button in the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    /// The words on the button, which also label it for a screen reader.
    pub label: String,
    pub action: Action,
    /// The strip's main answer, drawn filled.
    pub strong: bool,
}

/// One part of the strip, top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// The strip's heading.
    Title(String),
    /// The six digits both computers show.
    Code(String),
    /// What happens, or what the person does.
    Line(String),
    /// What to do when the other computer still has this one as paired.
    PeerStillPaired(String),
    /// What an answer would replace, and when to say the codes match.
    Replacement {
        title: String,
        advice: &'static str,
    },
    /// Several things under a line that announces them.
    List(Vec<Listed>),
    /// Something "They match" also allows while its box is ticked.
    Tick {
        label: String,
        ticked: bool,
    },
    /// Why the person's last answer or cancel didn't go through.
    Refusal(String),
    /// A command to type in a terminal on the other computer, as it is.
    Command(String),
    Buttons(Vec<Button>),
}

/// One thing of a list, and what more there is to say of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub words: String,
    pub more: Option<String>,
}

/// The computers the strip names.
#[derive(Clone, Copy)]
pub struct Names<'a> {
    /// The row's computer.
    pub name: &'a str,
    /// This computer, as the account names it.
    pub here: &'a str,
    /// This computer's pairing id, which the command for a computer with no
    /// app takes; none until Callosum's inventory gives it.
    pub here_id: Option<&'a str>,
    /// The account's computers as the page lists them, to know whether an
    /// old one has a row to go to.
    pub listed: &'a [Candidate],
    /// The row's computer was paired before, and being removed from the
    /// account ended that ([`super::needs_pairing_again`]).
    pub again: bool,
}

/// The keys for Computers while the open row shows a command to run on the
/// other computer, which `y` copies in place of the pairing id.
pub const HINTS_WITH_COMMAND: crate::pane_keys::Hints = &[
    ("\u{2191}\u{2193}", "Computer"),
    ("Enter", "Open or close"),
    ("\u{2192}\u{2190}", "Open or close"),
    ("Space", "Turn use on or off"),
    ("m n", "Codes match, or don\u{2019}t"),
    ("c", "Cancel pairing"),
    ("p", "Pair"),
    (COPY_COMMAND_KEY, "Copy the command"),
    ("e", "Removed computers"),
];

/// The key that ticks the box under the code, or takes the tick off.
pub const TICK_KEY: &str = "b";

/// The key that copies the command the open row shows, as `y` copies the
/// row's pairing id while it shows none.
pub const COPY_COMMAND_KEY: &str = super::COPY_ID_KEY;
/// What a screen reader calls that command's Copy.
pub const COPY_COMMAND: &str = "Copy the command";

/// What names one showing of the strip `parts` for its command's Copy, which
/// reads "Copied" until the strip changes: which pairing it is, and its
/// heading. None while it shows no command.
pub fn copy_place(pairing: &Pairing, parts: &[Part]) -> Option<String> {
    parts
        .iter()
        .any(|part| matches!(part, Part::Command(_)))
        .then(|| {
            let title = parts.iter().find_map(|part| match part {
                Part::Title(title) => Some(title.as_str()),
                _ => None,
            });
            format!("{}/{}", pairing.generation(), title.unwrap_or_default())
        })
}

/// How pairing goes, said before it starts.
pub const HOW: &str = "Pairing is started on both computers. Then both show one six-digit \
                       code, and you say on each whether the codes are the same.";

/// Why a computer that was paired has to be paired again.
const AGAIN: &str =
    "One of the two was removed from your account and has joined it again. That ended the pairing.";

/// Said after an end that may mean something sits between the computers.
const UNEXPECTED: &str = "If you didn\u{2019}t expect that, don\u{2019}t pair: something may sit between the two computers.";

/// The pairing with the computer `fingerprint`, under way or ended and not
/// yet put away.
pub fn session<'a>(pairing: &'a Pairing, fingerprint: &str) -> Option<&'a Session> {
    pairing
        .session
        .as_ref()
        .filter(|session| session.fingerprint == fingerprint)
}

/// Whether a pairing with the computer `fingerprint` is under way, which
/// the row's summary says.
pub fn under_way(pairing: &Pairing, fingerprint: &str) -> bool {
    session(pairing, fingerprint).is_some_and(|session| !session.step.ended())
}

/// The row's summary while a pairing with its computer is under way.
pub fn summary(computer: &Candidate) -> String {
    format!("{} · Pairing\u{2026}", platform(&computer.platform))
}

/// Whether the row of `computer` shows the pairing strip: the account lists
/// it as one this computer can pair with, or a pairing with it is under
/// way or has ended and its end isn't put away yet.
pub fn shows(computer: &Candidate, pairing: &Pairing) -> bool {
    available(computer) || session(pairing, &computer.fingerprint).is_some()
}

/// Older services can leave reachability unknown. Only a reported offline
/// computer loses the offer to start pairing.
pub(super) fn available(computer: &Candidate) -> bool {
    computer.state == "available" && !offline(computer)
}

/// What replaces the invitation in an idle offline row. An existing pairing
/// keeps its own instructions and controls so it can still be cancelled or closed.
pub fn shows_offline_note(computer: &Candidate, pairing: &Pairing) -> bool {
    computer.state == "available"
        && offline(computer)
        && session(pairing, &computer.fingerprint).is_none()
}

pub fn offline_note(
    computer: &Candidate,
    pairing: &Pairing,
    now: i64,
    zone: Zone,
) -> Option<String> {
    shows_offline_note(computer, pairing)
        .then(|| {
            let seen = computer.last_seen_ms.map_or_else(String::new, |at| {
                format!(", last seen {}", last_activity(now, at, zone))
            });
            format!("This computer isn’t connected{seen}. Turn it on and check that CortexKit runs there, then pair it here.")
        })
}

/// Whether a pairing with `computer` can start: the account lists it as
/// available, and no pairing is under way, since Callosum runs one at a
/// time.
fn can_start(computer: &Candidate, pairing: &Pairing) -> bool {
    available(computer)
        && pairing
            .session
            .as_ref()
            .is_none_or(|session| session.step.ended())
}

/// The actions the strip of `computer` offers now, in the order of its
/// buttons. A key acts only on an action offered here, as its button does.
pub fn offers(computer: &Candidate, pairing: &Pairing) -> Vec<Action> {
    use Action::{Cancel, Close, Match, Mismatch, Pair};
    let start = can_start(computer, pairing).then_some(Pair);
    let Some(session) = session(pairing, &computer.fingerprint) else {
        return start.into_iter().collect();
    };
    match &session.step {
        // What follows has a strip of its own (`onward`).
        Step::Paired { .. } => Vec::new(),
        Step::CopyOfThisComputer => vec![Close],
        step if step.ended() => start.into_iter().chain([Close]).collect(),
        Step::Code { .. } if session.confirming => Vec::new(),
        Step::Code { .. } if session.confirmed => vec![Cancel],
        Step::Code { .. } => vec![Match, Mismatch, Cancel],
        // The window can be cancelled once Callosum has said which it is.
        _ if session.window.is_some() => vec![Cancel],
        _ => Vec::new(),
    }
}

/// The paired computer that has the same computer ID as `computer`, when the
/// pairing with `computer` ended because of that and `listed`, the account's
/// computers, has a row for it.
pub fn old_one<'a>(
    computer: &Candidate,
    pairing: &'a Pairing,
    listed: &[Candidate],
) -> Option<&'a OldDevice> {
    let Step::Failed {
        reason,
        old_device: Some(old),
    } = &session(pairing, &computer.fingerprint)?.step
    else {
        return None;
    };
    (reason == ALREADY_PAIRED && listed.iter().any(|row| row.fingerprint == old.fingerprint))
        .then_some(old)
}

/// The strip in the row of `computer`. `automatic` is what pairing turns on
/// by itself, as Callosum's list of computers names it; `along` is the app
/// where "They match" takes it along; `also` says which other computers the
/// pairing reaches, too; `now` is the model's clock. Once the two are paired
/// the row shows what follows in its place (`onward`), so there is nothing
/// here.
pub fn strip(
    computer: &Candidate,
    names: Names<'_>,
    pairing: &Pairing,
    automatic: Option<&[AutomaticShare]>,
    along: Option<&Along>,
    also: Option<&Confirmation>,
    now: i64,
) -> Vec<Part> {
    let Names {
        name,
        here,
        here_id,
        listed,
        again,
    } = names;
    let session = session(pairing, &computer.fingerprint);
    let line = |words: String| Part::Line(words);
    let mut parts = match session {
        None => {
            if !available(computer) {
                return Vec::new();
            }
            let mut parts = if again {
                vec![
                    Part::Title(format!("{name} has to be paired with {here} again.")),
                    line(AGAIN.into()),
                ]
            } else {
                vec![Part::Title(format!(
                    "{name} isn\u{2019}t paired with {here}."
                ))]
            };
            parts.extend(automatic.into_iter().flat_map(turns_on));
            parts.push(line(HOW.into()));
            parts
        }
        Some(session) => {
            match &session.step {
                Step::Opening | Step::Waiting { .. } | Step::Connecting { .. } => {
                    let title = if matches!(session.step, Step::Connecting { .. }) {
                        format!("Connecting to {name}\u{2026}")
                    } else if super::offline(computer) {
                        // While the account service can't reach the other
                        // computer it can't answer there, so say what the
                        // wait is for instead of only that it is a wait.
                        format!("Waiting for {name} to come online")
                    } else {
                        format!("Waiting for {name}")
                    };
                    let there = format!(
                        "On {name}, open Computers in Alfonso and press \u{201c}Pair with {here}\u{201d}."
                    );
                    let mut parts = vec![Part::Title(title)];
                    if matches!(
                        session.step,
                        Step::Waiting {
                            peer_still_paired: true
                        } | Step::Connecting {
                            peer_still_paired: true
                        }
                    ) {
                        parts.push(Part::PeerStillPaired(format!(
                            "{name} still has this computer as paired. Unpair this computer there, then pair again there."
                        )));
                    }
                    match here_id {
                        Some(id) => {
                            parts.push(line(format!(
                                "{there} With no app there, run this in a terminal on {name}:"
                            )));
                            parts.push(Part::Command(format!("ck callosum pair --computer {id}")));
                        }
                        None => parts.push(line(there)),
                    }
                    parts.extend(session.expires_at.map(|at| {
                        line(format!("This closes by itself in {}.", countdown(at, now)))
                    }));
                    parts
                }
                Step::Code { code, .. } if session.confirming => vec![
                    Part::Title(format!("Verify it\u{2019}s you on {here}")),
                    Part::Code(code.clone()),
                    line(format!(
                        "{here} is asking. Answer its prompt to finish pairing."
                    )),
                ],
                Step::Code {
                    code,
                    peer_confirmed: true,
                    ..
                } if session.confirmed => vec![
                    Part::Title(format!("Pairing with {name}\u{2026}")),
                    Part::Code(code.clone()),
                    line("Both computers say they match.".into()),
                ],
                Step::Code {
                    code, confirm_by, ..
                } if session.confirmed => vec![
                    Part::Title(format!("Now answer on {name}")),
                    Part::Code(code.clone()),
                    line(format!(
                        "{here} says they match. {name} has {} to answer.",
                        countdown(*confirm_by, now)
                    )),
                ],
                Step::Code {
                    code,
                    confirm_by,
                    peer_confirmed,
                    ..
                } => {
                    let mut parts = vec![
                        Part::Title("Do both computers show this code?".into()),
                        Part::Code(code.clone()),
                    ];
                    // The other computer's answer takes the first line's
                    // place, so it can't push the buttons from under a press.
                    parts.push(line(if *peer_confirmed {
                        format!("{name} says they match.")
                    } else {
                        format!("Compare it with the code on {name}.")
                    }));
                    parts.push(line(format!(
                        "Answer within {}.",
                        countdown(*confirm_by, now)
                    )));
                    parts.extend(also.map(|also| line(also.words.clone())));
                    parts.extend(along.map(|along| line(along.words(name, here))));
                    parts.extend(along.and_then(|along| along.computers).map(|ticked| {
                        Part::Tick {
                            label: super::introductions::may_add_words(name, here),
                            ticked,
                        }
                    }));
                    parts
                }
                Step::Paired { .. } => Vec::new(),
                ended => vec![
                    Part::Title("Nothing was paired.".into()),
                    line(why(ended, session.cancelled, names)),
                ],
            }
        }
    };
    if let Some(old) = session.and_then(|session| session.step.takes_place_of()) {
        parts.push(Part::Replacement {
            title: format!("{} is already paired here, with the same computer ID.", old.name),
            advice: "If you set that computer up again, press They match, and this pairing takes its place. If it’s a copy of a computer you still use, press They don’t match.",
        });
    }
    if let Some(words) = session
        .filter(|session| !session.step.ended())
        .and_then(|session| session.refusal.as_ref())
    {
        parts.push(Part::Refusal(words.clone()));
    }
    let old = old_one(computer, pairing, listed).map(|_| Action::ShowOld);
    let buttons: Vec<_> = old
        .into_iter()
        .chain(offers(computer, pairing))
        .map(|action| Button {
            label: match action {
                Action::Pair => format!("Pair with {name}"),
                Action::Match => "They match".into(),
                Action::Mismatch => "They don\u{2019}t match".into(),
                Action::Cancel => "Cancel".into(),
                Action::Close => "Close".into(),
                Action::ShowOld => "Show the old one".into(),
            },
            action,
            // Pair is the strip's one answer before a pairing; after one
            // that ended without pairing it stands beside Close as an equal.
            strong: match action {
                Action::Pair => session.is_none(),
                // The one way on here: pairing again fails while the old one
                // is paired.
                Action::Match | Action::ShowOld => true,
                Action::Mismatch | Action::Cancel | Action::Close => false,
            },
        })
        .collect();
    if !buttons.is_empty() {
        parts.push(Part::Buttons(buttons));
    }
    parts
}

/// What pairing turns on by itself, said before it starts, built from the
/// modules' own words in Callosum's list: each share's label, with its
/// description where the module gives one.
pub fn turns_on(shares: &[AutomaticShare]) -> Vec<Part> {
    if shares.is_empty() {
        let nothing =
            "Pairing turns nothing on by itself: everything stays off until you turn it on.";
        return vec![Part::Line(nothing.into())];
    }
    let listed = shares.iter().map(|share| Listed {
        words: share.label.clone(),
        more: share.description.clone(),
    });
    let after = format!(
        "You can turn {} off afterwards. Everything else stays off until you turn it on.",
        which(shares.len())
    );
    vec![
        Part::Line("Once paired, each of the two computers can do this on the other:".into()),
        Part::List(listed.collect()),
        Part::Line(after),
    ]
}

/// What the newly paired computer can now do here, read from its own
/// switches in this computer's inventory, in the words of the modules that
/// own them. None until the inventory lists its switches.
pub(super) fn now_can(name: &str, here: &str, device: Option<&Device>) -> Option<NowCan> {
    let on: Vec<String> = device?
        .shares
        .as_ref()?
        .iter()
        .filter(|share| share.enabled)
        .map(|share| format!("\u{201c}{}\u{201d}", share.label))
        .collect();
    let words = if on.is_empty() {
        format!(
            "{name} can\u{2019}t do anything on {here} yet. Turn on what it may do in this row."
        )
    } else {
        format!(
            "{name} can now do this on {here}: {}. Turn {} off, or anything else on, in this row.",
            and_list(&on),
            which(on.len()),
        )
    };
    let short = (on.len() > NAMED_WHOLE)
        .then(|| format!("{name} can now do {} things on {here}.", on.len()));
    Some(NowCan { words, short })
}

/// How many things a computer may do that are all named at once.
const NAMED_WHOLE: usize = 2;

/// What a newly paired computer can now do here.
pub(super) struct NowCan {
    /// Each thing by name.
    pub(super) words: String,
    /// Only how many there are, when they are too many to name at once.
    pub(super) short: Option<String>,
}

/// How a sentence points back at `count` things it has named.
fn which(count: usize) -> &'static str {
    match count {
        1 => "it",
        2 => "either",
        _ => "any of them",
    }
}

/// Why a pairing ended without pairing, in one sentence of the app's own.
/// `cancelled` when the person here cancelled it.
fn why(step: &Step, cancelled: bool, names: Names<'_>) -> String {
    let Names { name, here, .. } = names;
    match step {
        Step::Declined { here: true } => "You said the codes don\u{2019}t match.".into(),
        Step::Declined { here: false } => {
            format!("{name} said the codes don\u{2019}t match. {UNEXPECTED}")
        }
        Step::Expired { here: true } if cancelled => "Pairing was cancelled.".into(),
        Step::Expired { here: true } => "The time to pair ran out.".into(),
        Step::Expired { here: false } => format!("{name} cancelled it, or its time ran out."),
        Step::CopyOfThisComputer => format!(
            "{name} has the same computer ID as this computer, as a copy of it would. {COPY_ADVICE}"
        ),
        Step::Failed { reason, old_device } => match reason.as_str() {
            ALREADY_PAIRED => match old_device {
                Some(old) => already_paired(name, old, names.listed),
                None => "This computer was paired here under an old key. Pair again.".into(),
            },
            // The two computers' own check found that their codes differ.
            "commit_mismatch" => {
                format!("The two computers didn\u{2019}t arrive at the same code. {UNEXPECTED}")
            }
            "confirm_failed" => {
                format!("Verifying it\u{2019}s you didn\u{2019}t complete on {here}.")
            }
            "peer_failed" => format!("Pairing failed on {name}."),
            "device_changed" => format!("{name} changed on the account during pairing."),
            "interrupted" => format!("The connection to {name} broke off."),
            _ => "The computers couldn\u{2019}t connect.".into(),
        },
        Step::Refused(words) => words.clone(),
        Step::Opening
        | Step::Waiting { .. }
        | Step::Connecting { .. }
        | Step::Code { .. }
        | Step::Paired { .. } => String::new(),
    }
}

/// Why a computer called `name` can't be paired while `old`, which has the
/// same computer ID, is: it was set up again, or it is a copy of the other,
/// such as a server image or a virtual machine. Callosum can't tell which, so
/// the words say what helps in each case. `old` goes by the name its row
/// among `listed` shows, where it has one.
fn already_paired(name: &str, old: &OldDevice, listed: &[Candidate]) -> String {
    let row = listed.iter().find(|row| row.fingerprint == old.fingerprint);
    let other = row.map_or(old.name.as_str(), |row| &row.name).trim();
    let same_name = other.to_lowercase() == name.trim().to_lowercase();
    // A device that gave no name comes with its fingerprint in its place.
    let other = if other.is_empty() || other == old.fingerprint {
        "another entry".to_owned()
    } else if same_name {
        format!("another entry called {other}")
    } else {
        other.to_owned()
    };
    format!(
        "{name} has the same computer ID as {other}, which is paired here. If you set {name} up \
         again, unpair the old entry first. If it\u{2019}s a copy of that computer, {COPY_ADVICE}"
    )
}

pub(super) const COPY_ADVICE: &str = "CortexKit can\u{2019}t use the copy as a computer of its own: install it on a system that never had CortexKit.";

/// A write a press in the strip sends once the input gate allows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// Open a pairing window with the computer `fingerprint`, called `name`.
    Open { fingerprint: String, name: String },
    /// Answer window `window`'s code, taking the app along where it goes with
    /// "They match".
    Answer {
        window: u64,
        matches: bool,
        along: Option<Along>,
        also_pairs: Vec<AlsoPair>,
        take_place_of: Option<String>,
    },
    /// End window `window` early.
    Cancel { window: u64 },
}

impl Write {
    /// The operation the press must authorize at the input gate: exactly
    /// this write.
    pub fn operation(&self) -> Operation {
        let (kind, target, choice) = match self {
            Self::Open { fingerprint, .. } => {
                (Op::CallosumPairOpen, fingerprint.clone(), "pair".into())
            }
            // It names everything the press allows, since more follows from it
            // than this one write.
            Self::Answer {
                window,
                along: Some(along),
                also_pairs,
                take_place_of,
                matches,
            } => {
                let mut operation = along.operation(*window);
                name_introductions(&mut operation.choice, also_pairs);
                name_replacement(&mut operation.choice, *matches, take_place_of.as_deref());
                return operation;
            }
            Self::Answer {
                window,
                matches,
                also_pairs,
                take_place_of,
                ..
            } => {
                let mut choice = if *matches { "match" } else { "mismatch" }.to_owned();
                name_introductions(&mut choice, also_pairs);
                name_replacement(&mut choice, *matches, take_place_of.as_deref());
                (Op::CallosumPairConfirm, window.to_string(), choice)
            }
            Self::Cancel { window } => {
                (Op::CallosumPairCancel, window.to_string(), "cancel".into())
            }
        };
        Operation {
            kind: kind.name(),
            target,
            choice,
        }
    }
}

fn name_replacement(choice: &mut String, matches: bool, fingerprint: Option<&str>) {
    if matches && let Some(fingerprint) = fingerprint {
        choice.push_str("; takes the place of ");
        choice.push_str(&serde_json::json!(fingerprint).to_string());
    }
}

fn name_introductions(choice: &mut String, pairs: &[AlsoPair]) {
    if !pairs.is_empty() {
        let computers: Vec<_> = pairs
            .iter()
            .map(|pair| (&pair.fingerprint, &pair.name))
            .collect();
        choice.push_str("; also pairs ");
        choice.push_str(&serde_json::json!(computers).to_string());
    }
}

/// What a press of `action` in the row of `computer` does.
#[derive(Debug, PartialEq, Eq)]
pub enum Press {
    /// Nothing: the strip doesn't offer it now, or an answer or a cancel is
    /// already on its way.
    Ignore,
    /// Put away a pairing that ended without pairing; nothing is sent.
    PutAway,
    /// Send this write, once the input gate allows it.
    Send(Write),
}

/// What a press of `action` in the row of `computer` does now.
/// [`Action::ShowOld`] sends nothing and only moves on the page
/// ([`old_one`]), so it isn't answered here. `along` is the app where it
/// goes along with "They match".
pub fn press(
    action: Action,
    computer: &Candidate,
    pairing: &Pairing,
    along: Option<Along>,
) -> Press {
    if !offers(computer, pairing).contains(&action) {
        return Press::Ignore;
    }
    let session = session(pairing, &computer.fingerprint).filter(|session| !session.sending);
    let window = session.and_then(|session| session.window);
    match (action, window) {
        (Action::Pair, _) => Press::Send(Write::Open {
            fingerprint: computer.fingerprint.clone(),
            name: computer.name.clone(),
        }),
        (Action::Match | Action::Mismatch, Some(window)) => Press::Send(Write::Answer {
            window,
            matches: action == Action::Match,
            along: along.filter(|_| action == Action::Match),
            also_pairs: session
                .filter(|_| action == Action::Match)
                .and_then(super::introductions::named)
                .unwrap_or_default()
                .to_vec(),
            take_place_of: session
                .filter(|_| action == Action::Match)
                .and_then(|session| session.step.takes_place_of())
                .map(|old| old.fingerprint.clone()),
        }),
        (Action::Cancel, Some(window)) => Press::Send(Write::Cancel { window }),
        (Action::Close, _) => Press::PutAway,
        (Action::Match | Action::Mismatch | Action::Cancel, None) | (Action::ShowOld, _) => {
            Press::Ignore
        }
    }
}

/// What stood under a code as it was drawn, and what "They match" beside it
/// allows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnderCode {
    /// The line about other computers.
    pub also: Option<Confirmation>,
    /// The box about adding computers, and whether it was ticked.
    pub computers: Option<bool>,
    /// The earlier pairing the note said would end.
    pub replacement: Option<OldDevice>,
}

/// A press from a drawn code also has to agree with what the person saw under
/// it. A changed line or box needs a fresh look and another press.
pub fn press_reviewed(
    action: Action,
    computer: &Candidate,
    pairing: &Pairing,
    along: Option<Along>,
    held: &crate::wire::computers::Computers,
    shown: &UnderCode,
) -> Press {
    if action == Action::Match && under_code(computer, pairing, along.as_ref(), held) != *shown {
        return Press::Ignore;
    }
    press(action, computer, pairing, along)
}

/// What a press on "They match" must have shown, from the current state.
pub fn under_code(
    computer: &Candidate,
    pairing: &Pairing,
    along: Option<&Along>,
    held: &crate::wire::computers::Computers,
) -> UnderCode {
    let session = session(pairing, &computer.fingerprint);
    UnderCode {
        also: session.and_then(|session| super::introductions::confirmation(held, session)),
        computers: along.and_then(|along| along.computers),
        replacement: session
            .and_then(|session| session.step.takes_place_of())
            .cloned(),
    }
}

#[cfg(test)]
mod tests;
