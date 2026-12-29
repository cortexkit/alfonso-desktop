//! A head's proposal to hire or retire an Alfonso, as an approval card: what
//! it shows, what the person can do with it, and how it reads once answered.
//!
//! The card answers the proposal's ask. Hire and a finished hold on Retire
//! answer "Approve", and Prefrontal then hires or retires on its own. Decline
//! opens a field for an optional reply to the head, and the field's Decline
//! answers "Decline", with the reply when one is written. Change first opens
//! the hire form filled from the proposal instead, whose Hire answers it with
//! the changes. Each press sends once; only the person's Try again sends the
//! same answer again, when none came back.
//!
//! A Catalog persona's card also holds the person's picks from the lists
//! the persona offers ([`super::picks`]), and its Hire sends them with the
//! approval once each list has its picks.

use crate::gate::Operation;
use crate::model::harness_name;
use crate::wire::agent_details::{Failure, Request};
use crate::wire::asks::{Pending, Refused};
use crate::wire::cloud_catalog::browse::short_name;
use crate::wire::hire::persona::{Change, Composed};
use crate::wire::hire::{
    self as wire, Answer, Decision, Outcome, Persona, ProposalIdentity, Proposed, Section,
};
use crate::wire::model_names::Names;

pub const NAME: &str = "Name";
pub const IN: &str = "In";
pub const ALFONSO: &str = "Fonso";
pub const DECLINE: &str = "Decline";
/// The card's Decline, which opens the field for a reply before anything
/// is sent; the field's own button is [`DECLINE`].
pub const DECLINE_OPENS_REPLY: &str = "Decline…";
pub const CHANGE_FIRST: &str = "Change first…";
pub const CLOSE: &str = "Close";
pub const TRY_AGAIN: &str = "Try again";
pub const SUBTITLE: &str = "Approval";
/// Leaves the reply for the card's own presses; the words stay kept.
pub const BACK: &str = "Back";
pub const REPLY_TOO_LONG: &str = "A reply takes at most 2,000 characters.";
/// Under a Catalog persona's name.
pub const FROM_CATALOG: &str = "From the Catalog. It is installed with this hire.";
/// The row naming what the head changed from the persona's own choices of
/// what the Alfonso may use.
pub const CHANGES: &str = "Changes";
/// The Persona row's button: a written persona's text, or a Catalog
/// persona's page in the Catalog.
pub const READ: &str = "Read\u{2026}";

/// The reply field's caption, which also names it to a screen reader.
pub fn reply_label(head: &str) -> String {
    format!("Tell {head} why (optional)")
}

/// Whether `reply` is within what Prefrontal takes, counted as it counts:
/// in characters, once trimmed.
pub fn reply_fits(reply: &str) -> bool {
    reply.trim().chars().count() <= wire::REPLY_MAX
}

pub fn title(head: &str, decision: &Decision) -> String {
    match decision {
        Decision::Hire(_) => format!("{head} proposes hiring a Fonso"),
        Decision::Retire { name, .. } => format!("{head} proposes retiring {name}"),
    }
}

/// The caption over the head's own words for why.
pub fn reason_caption(head: &str) -> String {
    format!("{}\u{2019}S REASON", head.to_uppercase())
}

pub fn retire_warning(name: &str) -> String {
    format!(
        "Retiring is permanent. {name}\u{2019}s chat is closed and can\u{2019}t be opened again, and \
         its name is freed."
    )
}

pub fn hire_words(name: &str) -> String {
    format!("Hire {name}")
}

pub fn hold_words(name: &str) -> String {
    super::super::details_dialog::hold_words(name)
}

pub fn reports_to(head: Option<&str>) -> String {
    match head {
        Some(head) => format!("Reports to {head}"),
        None => "Reports to you".into(),
    }
}

/// What the app holds that names a proposal's persona beyond the proposal.
#[derive(Clone, Copy, Debug, Default)]
pub struct Known<'a> {
    /// The title of a persona that comes with Prefrontal, and where it
    /// comes from: of the persona itself, or of the one a written persona is
    /// built on.
    pub title: Option<(&'a str, Option<&'a str>)>,
    /// Who published a Catalog persona, in the Catalog's words.
    pub publisher: Option<&'a str>,
}

/// The Persona row's words: its value and the line under it. `head` wrote
/// a written persona; `on_card` adds what approving it does, which the
/// hire form leaves out.
pub fn persona_words(
    persona: &Persona,
    known: Known<'_>,
    head: &str,
    on_card: bool,
) -> (String, Option<String>) {
    match persona {
        Persona::Builtin(id) => match known.title {
            Some((title, source)) => (title.to_owned(), source.map(str::to_owned)),
            // An installed Catalog persona goes by its package's name.
            None if id.starts_with('@') => (catalog_name(id, None, known.publisher), None),
            None => (id.clone(), None),
        },
        Persona::Catalog(package) => (
            catalog_name(
                &package.package,
                package.version.as_deref(),
                known.publisher,
            ),
            Some(FROM_CATALOG.into()),
        ),
        Persona::Composed(composed) => composed_words(composed, known, head, on_card),
    }
}

/// A Catalog persona as the Catalog names it: "hire-persona 1.0.0 from
/// CortexKit". Without the Catalog's word for the publisher, its scope
/// stands for it.
fn catalog_name(package: &str, version: Option<&str>, publisher: Option<&str>) -> String {
    let scope = package.split_once('/').map(|(scope, _)| scope.to_owned());
    let publisher = publisher.map(str::to_owned).or(scope);
    let mut name = short_name(package).to_owned();
    if let Some(version) = version {
        name = format!("{name} {version}");
    }
    match publisher {
        Some(publisher) => format!("{name} from {publisher}"),
        None => name,
    }
}

/// A written persona: "New: Issue Triage", and under it what it does, what
/// it is built on and who wrote it.
fn composed_words(
    composed: &Composed,
    known: Known<'_>,
    head: &str,
    on_card: bool,
) -> (String, Option<String>) {
    let base = known
        .title
        .map(|(title, _)| title.to_owned())
        .or_else(|| composed.extends.clone());
    let mut line: Vec<String> = composed
        .summary
        .iter()
        .map(|summary| sentence(summary))
        .collect();
    line.push(match base {
        Some(base) => format!("Built on {base}, written by {head}."),
        None => format!("Written by {head}."),
    });
    if on_card {
        line.push("It is saved in this workspace when you approve.".into());
    }
    (format!("New: {}", composed.title), Some(line.join(" ")))
}

/// `words` ending as a sentence does.
fn sentence(words: &str) -> String {
    let words = words.trim();
    if words.ends_with(['.', '!', '?']) {
        words.to_owned()
    } else {
        format!("{words}.")
    }
}

/// The Changes row: each change the head made to the persona's own choices
/// of what the Alfonso may use, named by the item's title where `title`
/// knows it (by kind and id) and by its id where nothing names it. None
/// when the head changed nothing.
pub fn changes_row(
    changes: &[Change],
    title: impl Fn(&str, &str) -> Option<String>,
    head: &str,
) -> Option<Row> {
    if changes.is_empty() {
        return None;
    }
    let words: Vec<String> = changes
        .iter()
        .map(|change| {
            let name = title(&change.kind, &change.id).unwrap_or_else(|| change.id.clone());
            match change.checked {
                Some(true) => format!("{name} on"),
                Some(false) => format!("{name} off"),
                None => format!("{name} changed"),
            }
        })
        .collect();
    Some(Row {
        label: CHANGES,
        value: words.join(", "),
        sub: Some(format!(
            "What {head} changed from the persona\u{2019}s own choices."
        )),
    })
}

/// One fact on the card: a caption, a value and a quieter line under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub label: &'static str,
    pub value: String,
    pub sub: Option<String>,
}

/// What a proposed hire's card states. `place` is the project's or the
/// workspace's name when the app holds it, `head` the Alfonso the hire
/// reports to (none reports to the person), `persona` the Persona row's
/// words ([`persona_words`]) and `changes` the Changes row, last.
///
/// A proposal into a project that froze the folder its chat starts in
/// shows it under In, as the proposal names it: approving sends the
/// proposal unchanged, and Prefrontal checks the folder then. One that
/// froze none shows no folder, since the card can't know which one
/// Prefrontal will use, unless the project is known to be made with no
/// folder (`private`), whose Alfonso starts in a private one.
pub fn hire_rows(
    proposed: &Proposed,
    place: Option<&str>,
    head: Option<&str>,
    persona: (String, Option<String>),
    changes: Option<Row>,
    names: &Names,
    private: bool,
) -> Vec<Row> {
    let (persona, source) = persona;
    let in_project = !matches!(proposed.placement, Some(wire::Placement::Cto { .. }));
    let starts_in = match (&proposed.start_folder, private) {
        _ if !in_project => None,
        (Some(folder), _) => Some(folder.clone()),
        (None, true) => Some(super::start::PRIVATE.to_owned()),
        (None, false) => None,
    };
    let mut rows = vec![
        Row {
            label: NAME,
            value: proposed.name.clone(),
            sub: None,
        },
        Row {
            label: IN,
            value: place.unwrap_or("A project").into(),
            sub: Some(reports_to(head)),
        },
    ];
    rows.extend(starts_in.map(|value| Row {
        label: super::STARTS_IN,
        value,
        sub: None,
    }));
    rows.extend([
        Row {
            label: super::IN_CHARGE_OF,
            value: proposed
                .purpose
                .clone()
                .unwrap_or_else(|| super::NO_PURPOSE.into()),
            sub: None,
        },
        Row {
            label: super::PERSONA,
            value: persona,
            sub: source,
        },
        Row {
            label: super::RUNS_ON,
            value: harness_name(&proposed.harness),
            sub: proposed
                .model
                .as_ref()
                .map(|model| super::selection_words(model, names)),
        },
    ]);
    rows.extend(changes);
    rows
}

/// What a proposed retirement's card states: the Alfonso, what it is in
/// charge of when the app holds that, and where it works.
pub fn retire_rows(
    name: &str,
    purpose: Option<&str>,
    place: Option<&str>,
    head: Option<&str>,
) -> Vec<Row> {
    vec![
        Row {
            label: ALFONSO,
            value: name.into(),
            sub: purpose.map(|purpose| format!("In charge of {purpose}")),
        },
        Row {
            label: IN,
            value: place.unwrap_or("A project").into(),
            sub: Some(reports_to(head)),
        },
    ]
}

/// What the card can do, in the order its footer shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Decline,
    ChangeFirst,
    Hire,
    HoldToRetire,
}

/// The card's presses: a hire can be changed first when the app can read
/// all of it; a retirement can't be changed, only declined or held.
pub fn offers(decision: &Decision) -> Vec<Offer> {
    match decision {
        Decision::Hire(proposed) => {
            let mut offers = vec![Offer::Decline];
            if proposed.changeable() {
                offers.push(Offer::ChangeFirst);
            }
            offers.push(Offer::Hire);
            offers
        }
        Decision::Retire { .. } => vec![Offer::Decline, Offer::HoldToRetire],
    }
}

/// How the answer to the card stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Open,
    Sending(Answer, Request),
    /// No answer came back; Try again sends the same answer again.
    Lost(Answer, Request),
    /// Prefrontal didn't take it, in words; the card stays as it was.
    Refused(Answer, String),
    /// The reviewed proposal is no longer open. The answer wasn't confirmed.
    Retired(String),
    /// A replacement needs its own review, not another press on this card.
    Revised(String),
    /// Prefrontal took the answer. For an approval, how it ended once read.
    Taken(Answer, Followed),
}

/// Reading how an approved proposal ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    Due,
    Reading,
    Read(Option<Outcome>),
    /// It couldn't be read; the card says the answer was taken.
    Failed,
}

pub const AFTER_MOVE: &str = "Open the proposal on the other computer to review it again. Your choices and reply here won’t go with it.";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub stage: Stage,
    /// The person's picks from a Catalog persona's lists.
    pub picked: super::picks::Picked,
    reviewed: Option<ProposalIdentity>,
    uncertain: bool,
    observed_agent: Option<String>,
}

impl Card {
    /// Opens a card on the exact proposal row the person is reviewing.
    pub fn reviewing(row: &Pending) -> Option<Self> {
        Some(Self {
            reviewed: Some(ProposalIdentity::of(row)?),
            ..Self::default()
        })
    }

    pub fn reviewed(&self) -> Option<&ProposalIdentity> {
        self.reviewed.as_ref()
    }

    /// Whether an attempt still lacks a definite outcome, even if a later
    /// attempt was refused and no further retry is offered.
    pub fn uncertain(&self) -> bool {
        self.uncertain
    }

    /// The result agent already seen in an outcome for this approval.
    pub fn observed_agent(&self) -> Option<&str> {
        self.observed_agent.as_deref()
    }

    /// Whether the presses that answer are offered.
    pub fn open(&self) -> bool {
        matches!(self.stage, Stage::Open | Stage::Refused(..))
    }

    pub fn sending(&self) -> bool {
        matches!(self.stage, Stage::Sending(..))
    }

    /// The answer a press on `answer` authorises for proposal `ask`, sent at
    /// `at`, or none while the card can't take one. `reply` is the person's
    /// words to the head, which go only with a decline; a reply longer than
    /// Prefrontal takes sends nothing.
    pub fn request(
        &self,
        ask: &str,
        answer: Answer,
        reply: Option<&str>,
        at: i64,
    ) -> Option<(Operation, Request)> {
        if !self.open() {
            return None;
        }
        if answer == Answer::Decline && reply.is_some_and(|reply| !reply_fits(reply)) {
            return None;
        }
        self.answer_request(wire::answer(ask, answer, reply, at))
    }

    /// The approval Hire's press authorises for proposal `ask`, sent at
    /// `at`, with the person's picks from `picks`, the lists the proposal
    /// offers. None while a list waits for its picks, or while the card
    /// can't take an answer.
    pub fn approve(&self, ask: &str, picks: &[Section], at: i64) -> Option<(Operation, Request)> {
        if picks.is_empty() {
            return self.request(ask, Answer::Approve, None, at);
        }
        if !self.open() || !self.picked.complete(picks) {
            return None;
        }
        self.answer_request(wire::approve_picked(
            ask,
            &self.picked.selections(picks),
            at,
        ))
    }

    fn answer_request(&self, request: Request) -> Option<(Operation, Request)> {
        let request = match &self.reviewed {
            Some(reviewed) => reviewed.bind_answer(request)?,
            None => request,
        };
        Some((request.operation(), request))
    }

    /// A press on option `id` of `section`, while the card can still take
    /// an answer. False when nothing changed.
    pub fn pick(&mut self, section: &Section, id: &str) -> bool {
        self.open() && self.picked.toggle(section, id)
    }

    /// Try again's request: the answer that got none, unchanged.
    pub fn retry(&self) -> Option<(Operation, Request)> {
        match &self.stage {
            Stage::Lost(_, request) => Some((request.operation(), request.clone())),
            _ => None,
        }
    }

    pub fn start(&mut self, answer: Answer, request: Request) {
        self.stage = Stage::Sending(answer, request);
    }

    /// Goes on with `request`, which an earlier card of this proposal sent and
    /// which nothing confirmed: Try again sends that very answer once more.
    pub fn resume(&mut self, answer: Answer, request: Request) {
        self.uncertain = true;
        self.stage = Stage::Lost(answer, request);
    }

    /// Takes Prefrontal's reply to `request`; false for a reply to another.
    pub fn finish(&mut self, request: &Request, result: Result<(), Refused>) -> bool {
        let Stage::Sending(answer, sent) = &self.stage else {
            return false;
        };
        if sent != request {
            return false;
        }
        let answer = *answer;
        self.stage = match result {
            Ok(()) => {
                self.uncertain = false;
                Stage::Taken(
                    answer,
                    if answer == Answer::Approve {
                        Followed::Due
                    } else {
                        Followed::Read(None)
                    },
                )
            }
            Err(refused) if refused.maybe_sent => {
                self.uncertain = true;
                Stage::Lost(answer, sent.clone())
            }
            Err(refused) if refused.closed => Stage::Retired(refused.reason),
            Err(refused) if refused.revised => Stage::Revised(refused.reason),
            Err(_) if self.uncertain => Stage::Lost(answer, sent.clone()),
            Err(refused) => Stage::Refused(answer, refused.reason),
        };
        true
    }

    /// Whether the window should read the proposal now, once.
    pub fn outcome_due(&self) -> bool {
        matches!(self.stage, Stage::Taken(_, Followed::Due))
    }

    pub fn start_outcome(&mut self) {
        if let Stage::Taken(_, followed @ Followed::Due) = &mut self.stage {
            *followed = Followed::Reading;
        }
    }

    pub fn finish_outcome(&mut self, result: Result<Option<Outcome>, Failure>) -> bool {
        let Stage::Taken(_, followed @ Followed::Reading) = &mut self.stage else {
            return false;
        };
        if let Ok(Some(outcome)) = &result
            && let Some(made) = &outcome.made
        {
            self.observed_agent = Some(made.clone());
        }
        *followed = result.map_or(Followed::Failed, Followed::Read);
        true
    }

    /// An approval Prefrontal is still carrying out is read again when the
    /// fleet changes, since the hire or retirement shows there first. False
    /// when nothing is left to read.
    pub fn read_again(&mut self) -> bool {
        match &mut self.stage {
            Stage::Taken(Answer::Approve, followed @ Followed::Read(_))
                if !matches!(
                    followed,
                    Followed::Read(Some(Outcome {
                        resolution: Some(_),
                        ..
                    }))
                ) =>
            {
                *followed = Followed::Due;
                true
            }
            _ => false,
        }
    }

    /// The Alfonso an approved hire made, once Prefrontal names it.
    pub fn made(&self) -> Option<&str> {
        match &self.stage {
            Stage::Taken(_, Followed::Read(Some(outcome))) => outcome.made.as_deref(),
            _ => None,
        }
    }

    /// What the card says in place of its presses, and whether it reads as a
    /// failure. `name` is the Alfonso proposed, `head` the proposer.
    pub fn line(&self, decision: &Decision, head: &str) -> Option<(String, bool)> {
        let (name, hiring) = match decision {
            Decision::Hire(proposed) => (proposed.name.as_str(), true),
            Decision::Retire { name, .. } => (name.as_str(), false),
        };
        let underway = || {
            if hiring {
                format!("Hiring {name}…")
            } else {
                format!("Retiring {name}…")
            }
        };
        Some(match &self.stage {
            Stage::Open => return None,
            Stage::Sending(Answer::Decline, _) => ("Declining…".into(), false),
            Stage::Sending(Answer::Approve, _) => (underway(), false),
            Stage::Lost(..) => (
                "No answer came, so it isn't known whether your answer arrived. Try again sends \
                 the same answer."
                    .into(),
                true,
            ),
            Stage::Refused(_, words) | Stage::Retired(words) | Stage::Revised(words) => {
                (words.clone(), true)
            }
            Stage::Taken(Answer::Decline, _) => (format!("You declined. {head} is told."), false),
            Stage::Taken(Answer::Approve, followed) => {
                let resolution = match followed {
                    Followed::Read(Some(Outcome {
                        resolution: Some(resolution),
                        ..
                    })) => resolution.as_str(),
                    Followed::Failed => {
                        return Some((
                            "Your answer was taken. How it went can't be read right now.".into(),
                            false,
                        ));
                    }
                    _ => return Some((underway(), false)),
                };
                outcome_words(resolution, decision, head)
            }
        })
    }
}

/// How an approved proposal ended, from its ask's resolution, and whether
/// that reads as a failure.
pub fn outcome_words(resolution: &str, decision: &Decision, head: &str) -> (String, bool) {
    match (decision, resolution) {
        (Decision::Hire(proposed), "started") => (format!("{} is hired.", proposed.name), false),
        (Decision::Hire(proposed), code) => {
            let model = proposed.model.as_ref().map_or_else(
                || "its model".to_owned(),
                |model| super::selection_words(model, &Names::default()),
            );
            let words = super::refusal(
                code,
                None,
                &proposed.name,
                &proposed.harness,
                &model,
                Some(head),
            );
            (format!("The hire stopped: {words}"), true)
        }
        (Decision::Retire { name, .. }, "retired") => (format!("{name} is retired."), false),
        (Decision::Retire { name, .. }, "retire_target_merged") => (
            format!("{name} had been merged into another Fonso, so there was nothing to retire."),
            true,
        ),
        // A head with heads still reporting to it can't be retired. The
        // phone app says the same words, which name the reports when the refusal
        // lists them; an ask's resolution carries only the code, so here
        // they go unnamed.
        (Decision::Retire { name, .. }, "has_reports") => (
            format!("{name} still has heads reporting to it. Move or retire them first."),
            true,
        ),
        (Decision::Retire { name, .. }, _) => (format!("{name} wasn't retired."), true),
    }
}
