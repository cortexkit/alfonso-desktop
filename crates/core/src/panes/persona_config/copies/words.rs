//! The words the Flows tab says each copy with: its title, the line saying
//! where it comes from, when it runs and how often, the sign before it, and
//! the facts its disclosure lists.
//!
//! Only what the reads report is said. When a copy runs is said in the words
//! the Flows page uses ([`crate::panes::flows::when_words`]). A maker is
//! never taken from the copy's owner, and a copy whose reads conflict says
//! nothing of where it comes from.

use std::borrow::Cow;

use super::super::FROM_PERSONA;
use super::super::flow_groups::ends_in_persona;
use super::{By, CopyRow, Link, Outcome, aligned, one_time_at, template_id};
use crate::panes::flows::{
    NameClock, Shape, flow_name, flow_package, instant, module_name, projected_heading,
    purpose_below, shape, when_words,
};
use crate::phrases::capitalized;
use crate::wire::agent_configuration::Configuration;
use crate::wire::flows::{Ends, Flow, Flows, Keeper, Maker, Template};
use crate::wire::health::ModuleNames;

/// The labels of a copy's disclosure, in the order its facts show.
pub const WHAT_IT_DOES: &str = "What it does";
pub const FROM: &str = "From";
pub const RUNS: &str = "Runs";
pub const ENDS: &str = "Ends";
pub const LAST_RUN: &str = "Last run";

/// How often a copy runs, under when it runs, where Basal confirms it.
pub const REPEATING_SCHEDULE: &str = "Repeating schedule";
pub const ONE_TIME_SCHEDULE: &str = "One-time schedule";
pub const ONE_TIME_REMINDER: &str = "One-time reminder";
pub const EVERY_MATCHING_EVENT: &str = "Every matching event";
/// What a copy whose author declared it ends after one match says, apart
/// from when it runs.
pub const FIRST_MATCH: &str = "Stops after the first match";
/// Where a copy the person added comes from.
pub const ADDED_BY_YOU: &str = "Added by you";

/// The sign before a copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    /// It runs on a schedule.
    Clock,
    /// It is a reminder: a reminder kind's copy with one instant to run at.
    Bell,
    /// It runs on events.
    Pulse,
    /// Nothing typed says what starts it, or it runs on both a schedule and
    /// events.
    Neutral,
}

/// One fact of a copy's disclosure: its label and what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: &'static str,
    pub value: String,
}

/// Everything the tab says of one copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyWords {
    pub title: String,
    /// The title is the copy's flow id, not words: it shows smaller.
    pub id_title: bool,
    /// Where it comes from, under its title; none when nothing says.
    pub source: Option<String>,
    /// When it runs: short words for a simple schedule or one event,
    /// else the trigger as Basal wrote it.
    pub when: Option<String>,
    /// How often it runs, under `when`, where Basal confirms it: never while
    /// its author declared an ending.
    pub cadence: Option<&'static str>,
    /// Its author declared it stops after the first match: said on its own,
    /// apart from when it runs.
    pub ends: Option<&'static str>,
    pub glyph: Glyph,
    /// The disclosure's facts, in the order of the labels above; a fact with
    /// nothing reported is left out.
    pub facts: Vec<Fact>,
}

impl CopyWords {
    /// What the fact labelled `label` says, when the disclosure has it.
    pub fn fact(&self, label: &str) -> Option<&str> {
        self.facts
            .iter()
            .find(|fact| fact.label == label)
            .map(|fact| fact.value.as_str())
    }

    /// Every word of the copy as sentences, for a screen reader: the row's
    /// lines, then each fact of its disclosure with its label.
    pub fn spoken(&self) -> String {
        let mut parts: Vec<Cow<'_, str>> = vec![Cow::Borrowed(self.title.as_str())];
        parts.extend(self.source.as_deref().map(Cow::Borrowed));
        parts.extend(self.when.as_deref().map(Cow::Borrowed));
        parts.extend(self.cadence.map(Cow::Borrowed));
        parts.extend(self.ends.map(Cow::Borrowed));
        parts.extend(
            self.facts
                .iter()
                .map(|fact| Cow::Owned(format!("{}: {}", fact.label, fact.value))),
        );
        parts
            .iter()
            .map(|part| sentence(part))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// What a copy's words are made from besides the copy.
pub struct Wording<'a> {
    /// The Alfonso, by its registry id, and its name.
    pub agent: &'a str,
    pub name: &'a str,
    /// Another Alfonso's name by its registry id, when it is known.
    pub agent_name: &'a dyn Fn(&str) -> Option<String>,
    pub names: &'a ModuleNames,
    /// The configuration as last read, whose rows map a package to its
    /// template id.
    pub configuration: &'a Configuration,
    /// The flow reads: Basal's templates and the Alfonso's persona list.
    pub held: &'a Flows,
    /// Now, on the model's clock, and the calendar instants are written in.
    pub clock: NameClock,
    /// The viewer's time zone by its IANA name, such as "Europe/Madrid". A
    /// schedule's wall time names its own zone whenever it isn't this one.
    pub zone_name: &'a str,
}

/// The words of `row`, one of the tab's copies.
pub fn copy_words(row: &CopyRow<'_>, wording: &Wording<'_>) -> CopyWords {
    let flow = row.flow;
    let (title, id_title) = title(flow, template(flow, wording), wording.clock);
    let source = source(row, wording);
    let mut facts = Vec::new();
    let mut fact = |label, value: Option<String>| {
        facts.extend(value.map(|value| Fact { label, value }));
    };
    fact(WHAT_IT_DOES, what_it_does(flow, &title));
    fact(FROM, from_fact(flow, source.as_ref(), wording));
    fact(RUNS, supplied(flow));
    if let Some(at) = flow.display.expires_at_ms {
        let label = if at <= wording.clock.now {
            super::ENDED
        } else {
            ENDS
        };
        fact(label, instant(at, wording.clock));
    }
    // A last run Basal didn't record, or one this app couldn't read, says
    // nothing either way: it is never read as a copy that hasn't run.
    fact(
        LAST_RUN,
        row.last_run
            .map(|(at, outcome)| last_run(at, outcome, wording.clock)),
    );
    if matches!(row.home, super::Home::History | super::Home::Attention)
        && let Some((_, Some(reason))) = &flow.disabled
        && !reason.trim().is_empty()
    {
        fact("Reason", Some(reason.clone()));
    }
    CopyWords {
        title,
        id_title,
        source: source.as_ref().map(Source::line),
        when: when_words(flow, wording.clock, wording.zone_name, wording.names),
        cadence: cadence(flow, row.reminder),
        ends: matches!(flow.display.ends, Some(Ends::FirstMatch)).then_some(FIRST_MATCH),
        glyph: glyph(flow, row.reminder),
        facts,
    }
}

/* ------------------------------------------------------------- the title */

/// The copy's title: Basal's name for it, with its times written for the
/// viewer; else its template's title; else its author's title, unless that
/// is only its flow id; else the flow id itself, which shows smaller. A row
/// that stands for a first install alone, with no flow stored for it, takes
/// the heading the Flows place gives it in place of all but Basal's name.
fn title(flow: &Flow, template: Option<&Template>, clock_at: NameClock) -> (String, bool) {
    if let Some(name) = flow
        .display
        .name
        .as_ref()
        .filter(|name| !name.text.trim().is_empty())
    {
        return (flow_name(name, clock_at).into_owned(), false);
    }
    if let Some(heading) = projected_heading(flow) {
        return (heading.words.trim().to_owned(), false);
    }
    if let Some(title) = template.and_then(|template| nonblank(template.title.as_deref())) {
        return (title.to_owned(), false);
    }
    match author_title(flow) {
        Some(title) => (title.to_owned(), false),
        None => (flow.id.clone(), true),
    }
}

/// The title the copy's author gave it, trimmed; none when blank or when it
/// is only the copy's flow id.
fn author_title(flow: &Flow) -> Option<&str> {
    nonblank(Some(&flow.title)).filter(|title| *title != flow.id)
}

/// The one template whose name is the copy's template id: the template the
/// copy records, else the template id the configuration's and the persona
/// list's rows carry for the package the copy's persona binding names.
/// None where no row lists that package, where the rows carry different
/// ids, or where two templates share the name: a template is never found
/// by a name made up from the package.
fn template<'a>(flow: &Flow, wording: &Wording<'a>) -> Option<&'a Template> {
    let display = &flow.display;
    let id = match (&display.template, &display.persona) {
        (Some(template), _) => Some(template.clone()),
        (None, Some(persona)) => mapped(&persona.package, wording),
        (None, None) => None,
    }
    .filter(|id| !id.trim().is_empty())?;
    let templates = wording.held.templates.as_ref()?.as_ref().ok()?;
    let mut named = templates.iter().filter(|template| template.name == id);
    let found = named.next()?;
    named.next().is_none().then_some(found)
}

/// The template id the rows listing `package` carry for it: those of the
/// configuration and of the persona list read for its persona.
fn mapped(package: &str, wording: &Wording<'_>) -> Option<String> {
    let list = aligned(wording.agent, wording.configuration, wording.held);
    let carried: Vec<&Option<String>> = wording
        .configuration
        .flows()
        .filter(|flow| flow.package == package)
        .map(|flow| &flow.template_id)
        .chain(
            list.into_iter()
                .flat_map(|list| &list.flows)
                .filter(|declaration| declaration.package == package)
                .map(|declaration| &declaration.template_id),
        )
        .collect();
    if carried.is_empty() {
        return None;
    }
    template_id(package, carried)
}

/* ------------------------------------------------------------ the source */

/// Where a copy comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    /// A persona keeps it, or the reads link it to a persona's declaration:
    /// by the persona's title, when one is known.
    Persona(Option<String>),
    /// A module keeps it: its id, and its name.
    Keeper { module: String, name: String },
    /// The Alfonso named here set it as a reminder.
    Reminder(String),
    /// The Alfonso named here made it from no template and no persona.
    Custom(String),
    /// The Alfonso named here made it.
    Agent(String),
    /// The module named here made it.
    Module(String),
    /// The person added it.
    You,
}

impl Source {
    /// The line under the copy's title.
    fn line(&self) -> String {
        match self {
            Self::Persona(title) => persona_line(title.as_deref()),
            Self::Keeper { name, .. } | Self::Agent(name) | Self::Module(name) => {
                format!("From {name}")
            }
            Self::Reminder(name) => format!("Reminder set by {name}"),
            Self::Custom(name) => format!("Custom automation by {name}"),
            Self::You => ADDED_BY_YOU.into(),
        }
    }

    /// The same, beside the disclosure's From label, which says "From"
    /// itself.
    fn fact(&self) -> String {
        match self {
            Self::Persona(title) => persona_named(title.as_deref()),
            Self::Keeper { name, .. } | Self::Agent(name) | Self::Module(name) => name.clone(),
            Self::Reminder(_) | Self::Custom(_) | Self::You => self.line(),
        }
    }

    /// Whether it names what keeps the copy, beside which its maker is
    /// named too.
    fn keeps(&self) -> bool {
        matches!(self, Self::Persona(_) | Self::Keeper { .. })
    }
}

/// "From the Alfonso persona", or "From the persona" without a title. A
/// title already ending in "persona" isn't given the word twice.
fn persona_line(title: Option<&str>) -> String {
    match title.map(str::trim).filter(|title| !title.is_empty()) {
        Some(title) if title.eq_ignore_ascii_case("persona") => FROM_PERSONA.into(),
        Some(title) => format!("From {}", persona_named(Some(title))),
        None => FROM_PERSONA.into(),
    }
}

/// A persona by its title, as "Alfonso persona", or "The persona" without
/// a title.
fn persona_named(title: Option<&str>) -> String {
    match title.map(str::trim).filter(|title| !title.is_empty()) {
        Some(title) if title.eq_ignore_ascii_case("persona") => "The persona".into(),
        Some(title) if ends_in_persona(title) => title.to_owned(),
        Some(title) => format!("{title} persona"),
        None => "The persona".into(),
    }
}

/// Where `row`'s copy comes from, in the order of what says so most
/// surely: a persona that keeps it or that the reads link it to, a module
/// that keeps it, then who Basal recorded made it. None when the reads
/// conflict over the copy, and when nothing says.
fn source(row: &CopyRow<'_>, wording: &Wording<'_>) -> Option<Source> {
    if row.link == Link::Conflict {
        return None;
    }
    let display = &row.flow.display;
    let persona_title = |id: Option<&str>| {
        display
            .persona
            .as_ref()
            .filter(|persona| id.is_none_or(|id| persona.id == id))
            .and_then(|persona| nonblank(persona.title.as_deref()))
    };
    match &display.managed_by {
        Some(Keeper::Persona { persona_id, title }) => {
            let title =
                nonblank(title.as_deref()).or_else(|| persona_title(Some(persona_id.as_str())));
            return Some(Source::Persona(title.map(str::to_owned)));
        }
        Some(Keeper::Module { module }) => {
            return Some(Source::Keeper {
                module: module.clone(),
                name: module_name(wording.names, module),
            });
        }
        // A keeper this app can't name says nothing of where the copy
        // comes from.
        Some(Keeper::Unknown) | None => {}
    }
    if matches!(
        row.link,
        Link::Kind {
            by: By::List | By::Configuration,
            ..
        }
    ) {
        return Some(Source::Persona(persona_title(None).map(str::to_owned)));
    }
    Some(match display.made_by.as_ref()? {
        Maker::Agent { agent_id } => {
            let name = agent_named(agent_id, wording)?;
            if row.reminder {
                Source::Reminder(name)
            } else if display.template.is_none() && display.persona.is_none() {
                Source::Custom(name)
            } else {
                Source::Agent(name)
            }
        }
        Maker::Module { module } => Source::Module(module_name(wording.names, module)),
        Maker::Operator => Source::You,
    })
}

/// An Alfonso's name: this one's, or another's when it is known.
fn agent_named(agent: &str, wording: &Wording<'_>) -> Option<String> {
    if agent == wording.agent {
        return nonblank(Some(wording.name)).map(str::to_owned);
    }
    (wording.agent_name)(agent).filter(|name| !name.trim().is_empty())
}

/// Who made the copy, beside the keeper `source` names: none when Basal
/// recorded no maker, when the maker is that keeper, or when the maker's
/// name isn't known.
fn maker(flow: &Flow, source: &Source, wording: &Wording<'_>) -> Option<String> {
    if !source.keeps() {
        return None;
    }
    let who = match flow.display.made_by.as_ref()? {
        Maker::Agent { agent_id } => agent_named(agent_id, wording)?,
        Maker::Module { module } => match source {
            Source::Keeper { module: keeper, .. } if keeper == module => return None,
            _ => module_name(wording.names, module),
        },
        Maker::Operator => "you".into(),
    };
    Some(format!("made by {who}"))
}

/// The disclosure's From fact: where the copy comes from, who made it
/// beside what keeps it, and the package and version Basal reports.
fn from_fact(flow: &Flow, source: Option<&Source>, wording: &Wording<'_>) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(source) = source {
        parts.push(source.fact());
        parts.extend(maker(flow, source, wording));
    }
    if let Some(package) = nonblank(flow_package(flow)) {
        parts.push(match flow.version {
            Some(version) => format!("{package} v{version}"),
            None => package.to_owned(),
        });
    }
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

/* ------------------------------------------------------- what it does */

/// What the copy does: its author's title first when the row shows another,
/// then its purpose unless that is the row's title, each said once.
fn what_it_does(flow: &Flow, shown: &str) -> Option<String> {
    let lead = author_title(flow).filter(|title| *title != shown.trim());
    let purpose = nonblank(purpose_below(flow));
    match (lead, purpose) {
        (Some(lead), Some(purpose)) if unpunctuated(lead) == unpunctuated(purpose) => {
            Some(purpose.to_owned())
        }
        (Some(lead), Some(purpose)) => Some(format!("{} {purpose}", sentence(lead))),
        (Some(words), None) | (None, Some(words)) => Some(words.to_owned()),
        (None, None) => None,
    }
}

/* ---------------------------------------------------------- when it runs */

/// The trigger as Basal wrote it, when it wrote one.
fn supplied(flow: &Flow) -> Option<String> {
    (!flow.trigger.trim().is_empty()).then(|| flow.trigger.clone())
}

/// How often the copy runs, where Basal confirms it: one instant, as a
/// reminder or not; or, while its author declared no ending, a repeating
/// schedule or every matching event.
fn cadence(flow: &Flow, reminder: bool) -> Option<&'static str> {
    let when = flow.display.when.as_ref()?;
    let started = shape(when);
    if matches!(started, Shape::Schedule(_)) && one_time_at(flow).is_some() {
        return Some(if reminder {
            ONE_TIME_REMINDER
        } else {
            ONE_TIME_SCHEDULE
        });
    }
    if flow.display.ends.is_some() || when.repeats != Some(true) {
        return None;
    }
    match started {
        Shape::Schedule(schedule)
            if schedule.at.is_none()
                && (schedule.cron.is_some() || schedule.interval.is_some()) =>
        {
            Some(REPEATING_SCHEDULE)
        }
        Shape::Events(_) => Some(EVERY_MATCHING_EVENT),
        Shape::Schedule(_) | Shape::Other => None,
    }
}

fn glyph(flow: &Flow, reminder: bool) -> Glyph {
    if reminder {
        return Glyph::Bell;
    }
    match flow.display.when.as_ref().map(shape) {
        Some(Shape::Schedule(_)) => Glyph::Clock,
        Some(Shape::Events(_)) => Glyph::Pulse,
        Some(Shape::Other) | None => Glyph::Neutral,
    }
}

/// How the copy last ran and when: "Failed · 1 May at 00:35".
fn last_run(at: i64, outcome: Outcome<'_>, clock_at: NameClock) -> String {
    let outcome = match outcome {
        Outcome::Succeeded => "Succeeded".into(),
        Outcome::Failed => "Failed".into(),
        Outcome::Other(words) => capitalized(&words.replace('_', " ")),
    };
    match instant(at, clock_at) {
        Some(when) => format!("{outcome} \u{b7} {when}"),
        None => outcome,
    }
}

/* -------------------------------------------------------------- helpers */

fn nonblank(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

const STOPS: [char; 4] = ['.', '!', '?', '\u{2026}'];

/// `words` as a sentence: with a full stop unless it already ends in one.
fn sentence(words: &str) -> Cow<'_, str> {
    if words.ends_with(STOPS) {
        Cow::Borrowed(words)
    } else {
        Cow::Owned(format!("{words}."))
    }
}

fn unpunctuated(words: &str) -> &str {
    words.trim_end_matches(STOPS)
}

#[cfg(test)]
mod tests;
