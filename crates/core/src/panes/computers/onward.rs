//! What follows once this computer and another one are paired from this app:
//! the row goes on, in the same place, to settling which of the two is the
//! main computer when each leads itself ([`super::main_computer`]), to
//! pairing the app itself with that computer and to letting the app answer
//! its questions ("Set up"). These
//! rules decide the step the strip in the computer's row shows, its words
//! and its buttons. Nothing here sends anything: each button is one press of
//! an operation another part already has, and a step moves on only when what
//! the app reads says that it is done.

use std::collections::BTreeMap;

use crate::panes::approval_key::{self, Row, RowAction, Tone as KeyTone};
use crate::wire::computers::{Candidate, Device};
use crate::wire::pairing::{Pairing, Step as PairingStep};

use super::desktop::{self, Joining, PairPart, PairState};
use super::main_computer::{self, Body, Card, Stage};
use super::pairing::{Names, NowCan, now_can, session};
use super::remote::Tone;

/// How far each computer paired from this app has come, by its fingerprint.
/// It is kept as long as the app runs, whichever rows are open, and until the
/// person ends it with "Not now" or "Done".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ways {
    ways: BTreeMap<String, Way>,
    /// How many of the app's own pairings have failed, which tells one
    /// failure from the next.
    failures: u64,
}

/// One computer on its way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    /// The account's list has shown the computer as paired since. Until then
    /// the list is only late; afterwards another state means that the two
    /// were unpaired again.
    listed: bool,
    /// The person went on from the first step, so what the pairing turned on
    /// isn't said again.
    went_on: bool,
    /// The earlier pairing the service says ended when this one succeeded.
    took_place_of: Option<String>,
    /// Why the app's own pairing with it last failed, until it is tried again.
    failed: Option<Failed>,
    /// Why the app wasn't taken along with the pairing of the computers,
    /// until it is paired by a press.
    refused: Option<String>,
    /// The app was added to the computer, though the account may name it as
    /// paired only a moment later.
    added: bool,
}

/// Why the app's own pairing ended without pairing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    title: Option<String>,
    words: String,
    danger: bool,
    /// The other computer doesn't let this one add apps, which a command
    /// there changes.
    not_allowed: bool,
    number: u64,
}

/// A pairing that has just ended paired, before the app has noted its way.
static NEW: Way = Way {
    listed: false,
    went_on: false,
    took_place_of: None,
    failed: None,
    refused: None,
    added: false,
};

impl Failed {
    /// Why this app wasn't added to the computer `name`, in `words`. `danger`
    /// when they warn of something between the computers.
    pub(super) fn of_app(name: &str, words: String, danger: bool, not_allowed: bool) -> Self {
        Self {
            title: Some(format!("Pairing this app with {name}")),
            words,
            danger,
            not_allowed,
            number: 0,
        }
    }
}

impl Ways {
    /// The way of the computer `fingerprint`, if it is on one: this app's
    /// pairing with it ended paired, and the person hasn't put it away.
    pub fn of<'a>(&'a self, pairing: &Pairing, fingerprint: &str) -> Option<&'a Way> {
        self.ways
            .get(fingerprint)
            .or_else(|| ended_paired(pairing, fingerprint).then_some(&NEW))
    }

    /// What this pairing replaced, even before the next poll saves its result.
    pub fn took_place_of<'a>(&'a self, pairing: &'a Pairing, fingerprint: &str) -> Option<&'a str> {
        if let Some(held) = session(pairing, fingerprint) {
            return replaced(&held.step);
        }
        self.ways.get(fingerprint)?.took_place_of.as_deref()
    }

    /// The ways after `pairing` and the account's `list`, when one was read:
    /// a pairing that ended paired begins one, and a computer that is being
    /// paired anew, or that was unpaired since, has none. None when nothing
    /// changes, so that nothing is drawn again for it.
    pub fn follow(&self, pairing: &Pairing, list: Option<&[Candidate]>) -> Option<Self> {
        let session = pairing.session.as_ref();
        let paired = session.filter(|session| matches!(session.step, PairingStep::Paired { .. }));
        if self.ways.is_empty() && paired.is_none() {
            return None;
        }
        let mut next = self.clone();
        if let Some(paired) = paired {
            next.ways
                .entry(paired.fingerprint.clone())
                .or_default()
                .took_place_of = replaced(&paired.step).map(str::to_owned);
        }
        next.ways.retain(|fingerprint, way| {
            if session
                .is_some_and(|session| session.fingerprint == *fingerprint && !session.step.ended())
            {
                return false;
            }
            let state = list
                .into_iter()
                .flatten()
                .find(|computer| computer.fingerprint == *fingerprint)
                .map(|computer| computer.state.as_str());
            match state {
                Some("paired") => way.listed = true,
                Some(_) if way.listed => return false,
                _ => {}
            }
            true
        });
        (next != *self).then_some(next)
    }

    /// The app's own pairing with `fingerprint` started: the last failure is
    /// over.
    pub fn trying(&mut self, fingerprint: &str) {
        let way = self.ways.entry(fingerprint.into()).or_default();
        way.went_on = true;
        way.failed = None;
        way.refused = None;
        way.added = false;
    }

    /// The app wasn't taken along with the pairing of the computers, for the
    /// reason in `words`. Its own pairing, by a press, is what is left.
    pub fn refuse(&mut self, fingerprint: &str, words: String) {
        self.ways.entry(fingerprint.into()).or_default().refused = Some(words);
    }

    /// The app was taken along and is added to `fingerprint`.
    pub fn added(&mut self, fingerprint: &str) {
        let way = self.ways.entry(fingerprint.into()).or_default();
        way.went_on = true;
        way.added = true;
    }

    /// The app is paired with `fingerprint`, or the person pressed Set up.
    pub fn went_on(&mut self, fingerprint: &str) {
        self.ways.entry(fingerprint.into()).or_default().went_on = true;
    }

    /// The app's own pairing with `fingerprint` ended without pairing it.
    pub fn fail(&mut self, fingerprint: &str, mut failed: Failed) {
        self.failures += 1;
        failed.number = self.failures;
        let way = self.ways.entry(fingerprint.into()).or_default();
        way.went_on = true;
        way.failed = Some(failed);
    }

    /// Whether the app was taken along and added to `fingerprint`.
    pub fn is_added(&self, fingerprint: &str) -> bool {
        self.ways.get(fingerprint).is_some_and(|way| way.added)
    }

    /// The person ended the way of `fingerprint`.
    pub fn end(&mut self, fingerprint: &str) {
        self.ways.remove(fingerprint);
    }
}

fn replaced(step: &PairingStep) -> Option<&str> {
    match step {
        PairingStep::Paired { took_place_of, .. } => Some(&took_place_of.as_ref()?.name),
        _ => None,
    }
}

/// Whether the pairing with `fingerprint` ended paired and isn't put away.
pub fn ended_paired(pairing: &Pairing, fingerprint: &str) -> bool {
    session(pairing, fingerprint)
        .is_some_and(|session| matches!(session.step, PairingStep::Paired { .. }))
}

/// Where the app itself stands with a computer on its way.
pub enum App<'a> {
    /// It isn't in the account, which it must be to pair with a computer.
    NotJoined,
    /// It is being added to the account, in the account's own card.
    Joining,
    /// The app hasn't read yet what it needs to pair.
    Reading,
    /// It is being paired with the computer of this name, one at a time.
    Busy(&'a str),
    /// It can be paired with the computer now.
    Ready,
    /// It was taken along with the pairing of the computers and is being
    /// added to the computer, with nothing for the person to press.
    Together,
    /// Its pairing with the computer is under way, or its end isn't known.
    Pairing(PairState<'a>),
    Paired,
}

impl App<'_> {
    /// Where the app stands before it has joined the account; none once it
    /// has.
    pub fn before_joining(joining: Option<&Joining>) -> Option<Self> {
        match joining {
            None => Some(Self::Reading),
            Some(Joining::Joined { .. }) => None,
            Some(Joining::NotJoined { .. } | Joining::Failed(_)) => Some(Self::NotJoined),
            Some(_) => Some(Self::Joining),
        }
    }
}

/// How a pairing of the app itself stands, once it has stopped.
pub enum End {
    Paired,
    Failed(Failed),
}

/// How the app's own pairing with `name` ended; none while it goes on, and
/// when its end isn't known, since the computer can still be asked for it.
/// `not_allowed` when the computer doesn't let this one add apps.
pub fn end(name: &str, state: PairState<'_>, not_allowed: bool) -> Option<End> {
    use PairState as S;
    match state {
        S::Granted | S::Superseded { pinned: true } => return Some(End::Paired),
        S::Connecting
        | S::Compare { .. }
        | S::AwaitingGrant
        | S::Checking
        | S::Unknown
        | S::StillUnknown
        | S::Refused { check: true, .. } => return None,
        S::Mismatch
        | S::Declined
        | S::Cancelled
        | S::NotGranted(_)
        | S::Superseded { pinned: false }
        | S::Refused { check: false, .. } => {}
    }
    let title = desktop::pairing_title(name, &state);
    let line = desktop::pairing(name, state)
        .into_iter()
        .find_map(|part| match part {
            PairPart::Line(line) => Some(line),
            _ => None,
        })?;
    Some(End::Failed(Failed {
        title,
        danger: matches!(line.tone, Tone::Danger),
        words: line.words,
        not_allowed,
        number: 0,
    }))
}

/// What a button of the strip asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// End the way here. Nothing is sent.
    NotNow,
    /// A button of the choice of a main computer, as it is on its card.
    Main(main_computer::Action),
    /// Pair with the main computer that this one isn't paired with yet.
    PairMain,
    /// Go on from the main computer to the next step. A choice that is left
    /// stands at the top of the page. Nothing is sent.
    LeaveMain,
    /// Show all that the paired computer may do here, or fold it again.
    ShowAll,
    /// Open the account card's choice of a sign-in. Nothing is sent.
    Join,
    /// Pair the app with the computer.
    PairApp,
    /// A button of the app's own pairing, as it is anywhere.
    App(desktop::Action),
    /// The approvals row's main button: Set up, Confirm or Check again.
    Approvals,
    /// Cancel beside Confirm.
    CancelApprovals,
    /// Put the finished way away. Nothing is sent.
    Done,
}

/// A button of the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: String,
    pub action: Action,
    /// The step's main answer, drawn filled.
    pub strong: bool,
    /// Off while the app still reads whether the press can do anything.
    pub enabled: bool,
    /// The pane key that does the same, shown beside it.
    pub key: Option<&'static str>,
}

/// One part of the strip, top to bottom.
pub enum Part {
    Title(String),
    /// What happens, or what the person does.
    Line(String),
    /// Something under way, or that the button waits for.
    Quiet(String),
    /// Why the step's last try didn't go through.
    Refusal(String),
    /// A state that needs a look, though nothing failed.
    Warning(String),
    /// A command to run in a terminal on the other computer, as it is.
    Command(String),
    /// The words a typed confirmation confirms, which must show whole.
    Summary(String),
    /// The choice of a main computer, or what follows it. Its buttons are in
    /// [`Strip::inner`].
    Main(Box<Card>),
    /// What the computer may do here now, folded to one line until
    /// [`Action::ShowAll`], whose button stands beside it.
    Fold {
        words: String,
        button: Button,
    },
    /// The lines and codes of the app's own pairing.
    Pairing(PairPart),
    Buttons(Vec<Button>),
}

/// The step a strip shows. Two draws of one step are the same step, however
/// their words change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The two computers are paired; one of them becomes the main computer.
    MainComputer,
    /// The two computers are paired; the app comes next.
    ComputersPaired,
    AppUnderWay,
    AppFailed,
    /// The app is paired; "Set up" comes next.
    AppPaired,
    Ready,
}

/// The strip of a computer on its way.
pub struct Strip {
    pub step: Step,
    /// Tells one failure from the next, so that "Copied" of an earlier one
    /// isn't shown on a later one.
    pub failure: Option<u64>,
    pub parts: Vec<Part>,
    /// The buttons drawn inside [`Part::Main`].
    pub inner: Vec<Button>,
}

impl Strip {
    pub fn buttons(&self) -> impl Iterator<Item = &Button> {
        self.parts
            .iter()
            .flat_map(|part| match part {
                Part::Buttons(buttons) => buttons.as_slice(),
                Part::Fold { button, .. } => std::slice::from_ref(button),
                _ => &[],
            })
            .chain(&self.inner)
    }

    /// The step's main button, or the last one when none is filled.
    pub fn main(&self) -> Option<&Button> {
        let shown = || self.buttons().filter(|b| b.action != Action::ShowAll);
        shown()
            .find(|button| button.strong)
            .or_else(|| shown().last())
    }

    /// The choice of a main computer, or what follows it, while the strip
    /// shows it.
    pub fn card(&self) -> Option<&Card> {
        self.parts.iter().find_map(|part| match part {
            Part::Main(card) => Some(&**card),
            _ => None,
        })
    }

    /// Names the step with its buttons, whether or not each can be pressed
    /// yet. While it stays the same, only lines of the step have changed.
    pub fn step_name(&self) -> String {
        let actions: Vec<_> = self
            .buttons()
            .map(|button| button.action)
            .filter(|action| *action != Action::Main(main_computer::Action::Cancel))
            .collect();
        format!("{:?}{actions:?}", self.step)
    }

    /// The command the strip shows, which its Copy copies.
    pub fn command(&self) -> Option<&str> {
        self.parts.iter().find_map(|part| match part {
            Part::Command(command) => Some(command.as_str()),
            Part::Main(card) => card.command(),
            _ => None,
        })
    }

    /// The step with what can be pressed on it. When it changes, the buttons
    /// on the screen do something else than those before them.
    pub fn offers(&self) -> (Step, Vec<(Action, bool)>) {
        let buttons = self.buttons();
        (self.step, buttons.map(|b| (b.action, b.enabled)).collect())
    }
}

/// What the strip is drawn from.
pub struct Facts<'a> {
    pub names: Names<'a>,
    pub way: &'a Way,
    pub took_place_of: Option<&'a str>,
    /// The computer's entry in this computer's inventory, whose switches say
    /// what the pairing turned on.
    pub device: Option<&'a Device>,
    pub app: App<'a>,
    /// The account had removed the computer before it joined it again.
    pub joined_again: bool,
    /// Where settling the main computer stands, while it is this row's step.
    pub main: Option<Stage>,
    /// The person asked for all that the computer may do here.
    pub shows_all: bool,
    /// What the computer's approvals row shows; none before there is a
    /// connection to read it over.
    pub approvals: Option<Row>,
}

/// The command that lets this computer add phones and desktop apps to the
/// computer it is run on. It replaces what was allowed before, so it names
/// both kinds.
pub fn allow_command(here_id: &str) -> String {
    format!("ck callosum remote-pair allow {here_id} --classes phone,app")
}

fn reading(name: &str) -> Part {
    Part::Quiet(format!("Reading what {name} allows\u{2026}"))
}

fn not_now() -> Button {
    Button {
        label: "Not now".into(),
        action: Action::NotNow,
        strong: false,
        enabled: true,
        key: Some("Esc"),
    }
}

fn main_button(label: impl Into<String>, action: Action, key: &'static str) -> Button {
    Button {
        label: label.into(),
        action,
        strong: true,
        enabled: true,
        key: Some(key),
    }
}

/// The strip in the row of the computer `facts` describe.
pub fn strip(facts: Facts<'_>) -> Strip {
    let Facts {
        names,
        way,
        took_place_of,
        device,
        app,
        joined_again,
        main,
        shows_all,
        approvals,
    } = facts;
    let Names { name, here, .. } = names;
    let replaced = took_place_of.map(|old| Part::Line(format!("It took the place of {old}.")));
    // The codes and the end of the app's own pairing stay in sight.
    if let Some(stage) = main.filter(|_| !matches!(app, App::Pairing(_))) {
        let mut strip = main_computer(name, here, stage);
        if let Some(part) = replaced {
            strip.parts.insert(1, part);
        }
        return strip;
    }
    let turned_on = (!way.went_on)
        .then(|| now_can(name, here, device))
        .flatten()
        .map(|can| turned_on(can, shows_all));
    let paired = || vec![Part::Title(format!("{name} and {here} are paired."))];
    let add_app = || {
        Part::Line(format!(
            "Next, add Alfonso to {name}. Then its Fonsos and chats show here."
        ))
    };
    let pair_app = |enabled| Button {
        enabled,
        ..main_button("Pair this app", Action::PairApp, "o")
    };
    let first = |line: Part, buttons: Vec<Button>| {
        let mut parts = paired();
        parts.push(line);
        (Step::ComputersPaired, parts, buttons)
    };
    let mut failure = None;
    let (step, mut parts, buttons) = match (app, &way.failed) {
        (App::Paired, _) => set_up(name, approvals),
        (App::NotJoined, _) => first(
            Part::Line(
                "Next, add Alfonso to your account. Then its Fonsos and chats can show here."
                    .into(),
            ),
            vec![
                not_now(),
                main_button("Join your account", Action::Join, "i"),
            ],
        ),
        (App::Joining, _) => first(
            Part::Line("Finish joining your account first, then this goes on.".into()),
            // The account card's own steps take Esc meanwhile.
            vec![Button {
                key: None,
                ..not_now()
            }],
        ),
        (App::Together, _) => first(
            Part::Quiet(format!("Adding Alfonso to {name}\u{2026}")),
            vec![not_now()],
        ),
        (App::Pairing(state), _) => under_way(name, state, joined_again),
        (app, Some(failed)) => {
            failure = Some(failed.number);
            app_failed(names, failed, app)
        }
        (App::Reading, None) => first(reading(name), vec![not_now(), pair_app(false)]),
        (App::Busy(other), None) => first(busy(other), vec![not_now(), pair_app(false)]),
        (App::Ready, None) => first(add_app(), vec![not_now(), pair_app(true)]),
    };
    // Said once the row is back at the press that is left.
    if step == Step::ComputersPaired
        && buttons
            .iter()
            .any(|button| button.action == Action::PairApp)
        && let Some(words) = &way.refused
    {
        parts.insert(1, Part::Refusal(words.clone()));
    }
    if step == Step::ComputersPaired
        && let Some(part) = replaced
    {
        parts.insert(1, part);
    }
    parts.extend(turned_on.filter(|_| {
        // Which of the steps comes first depends on what was done before.
        !matches!(step, Step::AppUnderWay | Step::AppFailed)
    }));
    if !buttons.is_empty() {
        parts.push(Part::Buttons(buttons));
    }
    Strip {
        step,
        failure,
        parts,
        inner: Vec::new(),
    }
}

/// What the paired computer may do here now. A long list folds to its count,
/// so that the step's buttons stay near the sentence they belong to.
fn turned_on(can: NowCan, shows_all: bool) -> Part {
    let NowCan { words, short } = can;
    let Some(short) = short else {
        return Part::Line(words);
    };
    Part::Fold {
        words: if shows_all { words } else { short },
        button: Button {
            label: if shows_all { "Show less" } else { "Show all" }.into(),
            action: Action::ShowAll,
            strong: false,
            enabled: true,
            key: Some("v"),
        },
    }
}

/// The step that settles the main computer, before the app is added.
fn main_computer(name: &str, here: &str, stage: Stage) -> Strip {
    let mut parts = vec![Part::Title(format!("{name} and {here} are paired."))];
    let mut inner = Vec::new();
    match stage {
        Stage::Line(words) => parts.push(Part::Quiet(words)),
        Stage::Settled { words, renamed } => {
            parts.push(Part::Line(words));
            parts.extend(renamed.into_iter().map(Part::Quiet));
            let done = main_button("Done", Action::LeaveMain, "Enter");
            parts.push(Part::Buttons(vec![done]));
        }
        Stage::Card(card) => {
            inner.extend(card.buttons().into_iter().map(|button| Button {
                label: button.label.clone(),
                action: Action::Main(button.action),
                strong: button.strong,
                enabled: button.enabled,
                key: Some(button.action.key()),
            }));
            inner.extend(card.pair().map(|pair| Button {
                enabled: !pair.resting,
                strong: !pair.resting,
                ..main_button(pair.label.clone(), Action::PairMain, "o")
            }));
            // While the join is at work or asks, its own buttons are the
            // ways on.
            let leaves = matches!(card.body, Body::Boxes(..) | Body::Waits(_));
            parts.push(Part::Main(Box::new(card)));
            if leaves {
                parts.push(Part::Buttons(vec![Button {
                    action: Action::LeaveMain,
                    ..not_now()
                }]));
            }
        }
    }
    Strip {
        step: Step::MainComputer,
        failure: None,
        parts,
        inner,
    }
}

fn busy(other: &str) -> Part {
    Part::Quiet(format!("This app is still being paired with {other}."))
}

type Shown = (Step, Vec<Part>, Vec<Button>);

/// The app's own pairing, in its own words. Where only its end isn't known,
/// "Not now" stands in place of its Done.
fn under_way(name: &str, state: PairState<'_>, joined_again: bool) -> Shown {
    let mut parts: Vec<Part> = desktop::pairing_title(name, &state)
        .map(Part::Title)
        .into_iter()
        .collect();
    if joined_again {
        let line = desktop::joined_again(name, &state);
        parts.extend(line.map(|line| Part::Pairing(PairPart::Line(line))));
    }
    for part in desktop::pairing(name, state) {
        let PairPart::Buttons(shown) = part else {
            parts.push(Part::Pairing(part));
            continue;
        };
        let mut buttons: Vec<Button> = shown
            .into_iter()
            .map(|button| match button.action {
                desktop::Action::Done => not_now(),
                action => Button {
                    label: button.label.into_owned(),
                    action: Action::App(action),
                    strong: matches!(button.look, desktop::Look::Primary | desktop::Look::Armed)
                        || action == desktop::Action::Check,
                    enabled: true,
                    key: action.key(),
                },
            })
            .collect();
        // "Not now" comes first, as at every other step.
        buttons.sort_by_key(|button| button.action != Action::NotNow);
        parts.push(Part::Buttons(buttons));
    }
    (Step::AppUnderWay, parts, Vec::new())
}

/// The app's own pairing failed: its reason, and a new try in the same place.
fn app_failed(names: Names<'_>, failed: &Failed, app: App<'_>) -> Shown {
    let Names {
        name,
        here,
        here_id,
        ..
    } = names;
    let mut parts: Vec<Part> = failed.title.clone().map(Part::Title).into_iter().collect();
    match here_id.filter(|_| failed.not_allowed) {
        Some(id) => {
            parts.push(Part::Line(format!(
                "{name} doesn\u{2019}t let {here} add apps yet. Run this on {name}, then press \
                 Try again:"
            )));
            parts.push(Part::Command(allow_command(id)));
        }
        None if failed.danger => parts.push(Part::Refusal(failed.words.clone())),
        None => parts.push(Part::Line(failed.words.clone())),
    }
    match app {
        App::Reading => parts.push(reading(name)),
        App::Busy(other) => parts.push(busy(other)),
        _ => {}
    }
    let again = Button {
        enabled: matches!(app, App::Ready),
        ..main_button("Try again", Action::PairApp, "o")
    };
    (Step::AppFailed, parts, vec![not_now(), again])
}

/// The app is paired: letting it answer the computer's questions is what is
/// left, unless that is set up too. `row` is what the computer's approvals
/// row shows.
fn set_up(name: &str, row: Option<Row>) -> Shown {
    let title = Part::Title(format!("Alfonso can use {name} now."));
    let inert = |label: &str| Button {
        enabled: false,
        ..main_button(label, Action::Approvals, "s")
    };
    let Some(row) = row else {
        return (
            Step::AppPaired,
            vec![title, reading(name)],
            vec![not_now(), inert("Set up")],
        );
    };
    let why: Vec<Part> = row
        .refusal
        .map(|refusal| refusal.words)
        .into_iter()
        .chain(row.note)
        .map(Part::Refusal)
        .collect();
    let last = || {
        Part::Line(format!(
            "Last, let Alfonso answer {name}\u{2019}s questions, so that you don\u{2019}t need \
             the terminal there."
        ))
    };
    let mut parts = vec![title];
    let buttons = match row.action {
        RowAction::TurnOff => {
            let mut parts = vec![
                Part::Title(format!("{name} is ready.")),
                Part::Line("You see its Fonsos here, and can answer for it.".into()),
            ];
            parts.extend(why);
            let done = main_button("Done", Action::Done, "Enter");
            return (Step::Ready, parts, vec![done]);
        }
        RowAction::Busy if row.button.is_empty() => {
            parts.push(if row.status == approval_key::READING {
                reading(name)
            } else {
                Part::Quiet(row.status)
            });
            vec![not_now(), inert("Set up")]
        }
        RowAction::Busy => {
            parts.push(Part::Quiet(row.status));
            vec![not_now(), inert(&row.button)]
        }
        RowAction::SetUp | RowAction::SetUpAgain => {
            parts.push(last());
            if row.tone == KeyTone::Warn {
                parts.push(Part::Warning(row.status));
            }
            let label = if why.is_empty() {
                "Set up"
            } else {
                "Try again"
            };
            vec![not_now(), main_button(label, Action::Approvals, "s")]
        }
        RowAction::Confirm => {
            parts.push(Part::Summary(row.status));
            vec![
                Button {
                    label: approval_key::CANCEL.into(),
                    action: Action::CancelApprovals,
                    key: Some("c"),
                    ..not_now()
                },
                main_button(approval_key::CONFIRM, Action::Approvals, "s"),
            ]
        }
        RowAction::CheckAgain => {
            parts.push(Part::Warning(row.status));
            vec![
                not_now(),
                main_button(approval_key::CHECK_AGAIN, Action::Approvals, "r"),
            ]
        }
    };
    parts.extend(why);
    (Step::AppPaired, parts, buttons)
}

#[cfg(test)]
mod tests;
