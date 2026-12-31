//! What the Flows place shows about automations installed on this computer,
//! and on the paired ones (`elsewhere`). Both the list and the details use the
//! same scope and pick in this computer's flow store.

use crate::clock::Zone;
use crate::phrases::capitalized;
use std::borrow::Cow;
use std::time::{Duration, Instant};

use crate::gate::Operation;
use crate::model::{Model, ago_phrase, clock, day};
use crate::wire::flows::{
    Audience, FirstAttempt, Flow, Flows, InstallHold, Keeper, KeyNeeded, Name, OverReason,
    Overview, Run, Scope, Standing, Toggle,
};
use crate::wire::health::ModuleNames;

mod actions;
mod attempt;
mod elsewhere;
mod group;
mod list;
mod name;
pub mod restore;
mod scope;
mod templates;
mod values;
mod when;
pub use actions::*;
pub use attempt::*;
pub use elsewhere::*;
pub use group::*;
pub use list::*;
pub use name::*;
pub use scope::*;
pub use templates::*;
pub use when::*;
#[cfg(test)]
mod attempt_tests;
#[cfg(test)]
mod details_tests;
#[cfg(test)]
mod elsewhere_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod place_tests;
#[cfg(test)]
mod values_tests;

/// Saved layouts, links and commands refer to the place by this stable id.
pub const SAVED_PLACE_ID: &str = "Flows";
/// The heading over the installed automations.
pub const LIST_TITLE: &str = "Automations";
/// The heading over the picked flow.
pub const DETAILS_TITLE: &str = "Automation";
/// How long the uninstall button waits for the person's second press.
pub const ARMED_FOR: Duration = Duration::from_secs(5);
/// Said under a persona flow's Turn off or Turn on when Prefrontal refused
/// the change or its list couldn't be read again after it.
pub const SWITCH_REFUSED: &str = "This automation can’t be turned off here.";

fn over_words(flow: &Flow) -> Option<&str> {
    Some(match flow.over_reason.as_ref()? {
        OverReason::ReminderSkippedByUndo => {
            "This reminder came due while a restored copy of the data was in use. \
             It may already have been sent, so it wasn’t sent again."
        }
        OverReason::AutomationSkippedByUndo => {
            "This automation came due while a restored copy of the data was in use. \
             It may already have run, so it wasn’t run again."
        }
        OverReason::Other(message) => message,
    })
}

/// A reminder can run once when resumed late. An empty run history does not
/// prove that it will: a previous run can have left the history already.
fn resume_hint(
    flow: &Flow,
    full: Option<&crate::wire::flows::Details>,
    now: i64,
) -> Option<&'static str> {
    let at = only_time(flow)?;
    if flow.display.when.as_ref()?.repeats != Some(false) {
        return None;
    }
    if at > now {
        return Some("This automation has one scheduled time.");
    }
    let reminder = matches!(
        flow.display.template.as_deref(),
        Some("remind-at" | "cortexkit--flow-remind-at")
    );
    if reminder
        && flow.last_run.is_none()
        && full.is_none_or(|details| details.runs.is_empty())
        && flow.display.expires_at_ms.is_none_or(|end| end > now)
    {
        return Some("This reminder is due. It may run as soon as you resume it.");
    }
    Some("The scheduled time has passed.")
}

const MOVED_PENDING_APPROVAL: &str = "moved_pending_approval";

/// The change the person confirms with the second press.
pub fn uninstall_operation(id: &str) -> Operation {
    Operation {
        kind: "flow.uninstall",
        target: id.into(),
        choice: "uninstall".into(),
    }
}

/// How a computer check names a flow whose title it can't say safely.
pub const SELECTED_FLOW: &str = "the selected automation";

/// The longest title, in Unicode scalar values after its spaces are
/// collapsed, that a computer check says; a longer one gives way to
/// [`SELECTED_FLOW`], so every check's sentence stays short.
const CHECKED_TITLE_MAX: usize = 80;

/// How the system's computer check names `flow` for an action on it: “the
/// flow” and the title its details show, or [`SELECTED_FLOW`]. The title is
/// left out when it is only the flow's id (`small_title` in [`details`]),
/// equal to that id, empty, too long, or holds a character that could hide
/// or reorder what the person reads in the check (a control or format
/// character such as a bidi control or zero-width space, a line or
/// paragraph separator) or make it read like a path (`/`, `\`). That test
/// runs before spaces are collapsed, so a tab or a line break inside a title
/// leaves it out. Otherwise each run of white space becomes one space and
/// the ends are trimmed; nothing else is changed. Never an id, a package or
/// words from the description in place of the title.
pub fn checked_flow(held: &Flows, flow: &Flow, at: NameClock) -> String {
    let (title, id_only) = flow_title(held, flow, at);
    match checked_title(&title, &flow.id).filter(|_| !id_only) {
        Some(title) => format!("the automation {title}"),
        None => SELECTED_FLOW.into(),
    }
}

/// `title` as a computer check may say it ([`checked_flow`]), or None.
fn checked_title(title: &str, id: &str) -> Option<String> {
    use icu_properties::{CodePointMapData, props::GeneralCategory as Gc};
    let categories = CodePointMapData::<Gc>::new();
    let unsafe_char = |ch: char| {
        ch == '/'
            || ch == '\\'
            || matches!(
                categories.get(ch),
                Gc::Control | Gc::Format | Gc::LineSeparator | Gc::ParagraphSeparator
            )
    };
    if title.chars().any(unsafe_char) {
        return None;
    }
    let collapse = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = collapse(title);
    let count = words.chars().count();
    ((1..=CHECKED_TITLE_MAX).contains(&count) && words != collapse(id)).then_some(words)
}

/// What the title the details show for a flow is made from, without the
/// clock: Basal's name with its parts, else the template's title or the
/// flow's own, its id, and whether the id stands in for a title. A name
/// with a time in it is written again for each day (“tomorrow” becomes
/// “today”), so a check compares these, not the written title, and a day
/// passing alone does not end it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleSource {
    name: Option<Name>,
    shown: Option<String>,
    title: String,
    id: String,
    id_only: bool,
}

pub fn title_source(held: &Flows, flow: &Flow) -> TitleSource {
    let name = named(flow);
    // Only a name's time parts read the clock, and a name is kept whole.
    let (shown, id_only) = flow_title(held, flow, NameClock::default());
    TitleSource {
        name: name.cloned(),
        shown: name.is_none().then(|| shown.into_owned()),
        title: flow.title.clone(),
        id: flow.id.clone(),
        id_only,
    }
}

/// The agents whose names the details of `flow` show, by id, each once,
/// in the order [`details`] first names them: whom it reaches, its owner,
/// who paused it, installed it or asked for a version, and whom its output
/// goes to. A name the details show can change before the flow does, so a
/// check on the flow compares these agents' names, and only theirs.
pub fn named_agents(held: &Flows, flow: &Flow) -> Vec<String> {
    let named = std::cell::RefCell::new(Vec::<String>::new());
    let name = |id: &str| {
        let mut named = named.borrow_mut();
        if !named.iter().any(|seen| seen == id) {
            named.push(id.to_owned());
        }
        String::new()
    };
    let owner = flow.owner.as_deref();
    // The same cases, in the same order, as `details` and the words it
    // calls on: the state, where it came from, Reaches, Owner, Paused by.
    if flow
        .display
        .persona
        .as_ref()
        .is_some_and(|persona| persona.off)
        && unsettled(flow).is_none()
        && let Some(owner) = owner
    {
        name(owner);
    }
    if flow.stored()
        && flow.display.template.is_none()
        && flow.display.persona.is_none()
        && group_key(flow).is_none()
        && let Some(crate::wire::flows::Maker::Agent { agent_id }) = &flow.display.made_by
    {
        name(agent_id);
    }
    reach(flow, name);
    if let Some(owner) = owner.filter(|_| flow.audience.is_some()) {
        name(owner);
    }
    // The rest is a stored flow's alone.
    if !flow.stored() {
        return named.into_inner();
    }
    if flow.disabled.as_ref().is_some_and(|(by, reason)| {
        by.as_deref() == Some("owner") && reason.as_deref() != Some(MOVED_PENDING_APPROVAL)
    }) && let Some(owner) = owner
    {
        name(owner);
    }
    if let Some(Ok(full)) = held.details.get(&flow.id) {
        for sink in &full.sinks {
            sink_name(flow, sink, name);
        }
        for by in full
            .installs
            .iter()
            .filter_map(|i| i.requested_by.as_deref())
        {
            name(by);
        }
    }
    named.into_inner()
}

/// Either pane needs the overview: the details resolve their pick from it.
pub fn wants_overview(list_visible: bool, details_visible: bool) -> bool {
    list_visible || details_visible
}

pub fn uninstall_key(key: &str) -> bool {
    matches!(key, "x" | "delete" | "backspace")
}

/// Keeps one row's pick for both panes and cancels any pending uninstall
/// confirmation. Modules opened under another flow's "It may call" close.
pub fn pick(held: &mut Flows, id: String) {
    pick_on(held, None, id);
}

/// [`pick`] for the flow `id` of the paired computer `computer`, or of this
/// one. `place` is this computer's store, which holds the pick.
pub fn pick_on(place: &mut Flows, computer: Option<&str>, id: String) {
    let here = computer.is_none();
    place.opened_calls.retain(|(flow, _)| here && *flow == id);
    place.picked = Some(id);
    place.picked_on = computer.map(str::to_owned);
    place.armed = None;
}

/// Opens or closes one module's operations under a flow's "It may call".
pub fn toggle_calls(held: &mut Flows, flow: &str, module: &str) {
    let key = (flow.to_owned(), module.to_owned());
    if !held.opened_calls.remove(&key) {
        held.opened_calls.insert(key);
    }
}

/// Moves a scrolled details pane by lines, or to an end, in points from its top.
pub fn scroll_details(by: isize, offset: f32, max: f32) -> f32 {
    match by {
        isize::MIN => 0.,
        isize::MAX => max,
        by => (offset + 48. * by as f32).clamp(0., max),
    }
}

/// Why the pane, or a section in it, has nothing yet to show.
#[derive(Debug, PartialEq, Eq)]
pub enum Notice<'a> {
    Reading,
    Failed(&'a str),
    Empty(&'static str),
}

impl Notice<'_> {
    /// The pane's words given the most recent read and any previously held answer.
    pub fn words(&self) -> &str {
        match self {
            Self::Reading => "Reading…",
            Self::Failed(reason) => reason,
            Self::Empty(words) => words,
        }
    }
}

/// The dot's meaning; the front end supplies the matching palette colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Muted,
    Running,
    Failed,
    Approval,
    Warning,
}

/// Why a list of `sources` has no overview of `scope` to show yet: it is
/// still being read, or this computer's couldn't be. Paired computers each
/// have a line of their own that says why.
fn first_notice<'a>(sources: &Sources<'a>, scope: &Scope) -> Result<(), Notice<'a>> {
    if let Some(here) = sources.of(None).filter(|_| !sources.named) {
        return overview(here.held, scope).map(|_| ());
    }
    let reading = |source: &Source<'_>| match source.computer {
        None => !source.held.lists.contains_key(scope),
        Some(_) => source.standing == Standing::Reading,
    };
    if sources.list.is_empty() || sources.list.iter().any(reading) {
        return Err(Notice::Reading);
    }
    Ok(())
}

fn overview<'a>(held: &'a Flows, scope: &Scope) -> Result<&'a Overview, Notice<'a>> {
    match held.lists.get(scope) {
        Some(Ok(overview)) => Ok(overview),
        Some(Err(reason)) => Err(Notice::Failed(reason)),
        None => Err(Notice::Reading),
    }
}

/// A Fonso's name, to stand inside a sentence. One the fleet doesn't list,
/// because it was deleted or its computer isn't known here, is "a Fonso", as
/// on the other pages: its id says nothing to the person.
pub(crate) fn agent_name(model: &Model, id: &str) -> String {
    model
        .agent(id)
        .map_or_else(|| "a Fonso".into(), |a| a.name.clone())
}

fn purpose(flow: &Flow) -> Option<&str> {
    (!flow.purpose.trim().is_empty()).then_some(&flow.purpose)
}

/// One line in the details, with its label and value read together.
pub struct Fact {
    /// The app's own word, or a name that a flow's template gives a value.
    pub label: Cow<'static, str>,
    pub value: String,
    /// The Fonso the value names, whose avatar stands before it.
    pub agent: Option<String>,
    /// The label and the value as one sentence, for a screen reader.
    pub spoken: String,
    /// The key this line says is needed, on a line that says one is.
    pub key: Option<KeyNeeded>,
}

impl Fact {
    fn new(label: impl Into<Cow<'static, str>>, value: String) -> Self {
        let label = label.into();
        let spoken = format!("{label}: {value}");
        Self {
            label,
            value,
            agent: None,
            spoken,
            key: None,
        }
    }

    /// Who `flow` reaches.
    fn reaches(flow: &Flow, name: impl Fn(&str) -> String) -> Self {
        Self {
            agent: reached_agent(flow).map(str::to_owned),
            ..Self::new("Reaches", reach(flow, name))
        }
    }

    fn owner(owner: &str, name: impl Fn(&str) -> String) -> Self {
        Self {
            agent: Some(owner.to_owned()),
            ..Self::new("Owner", capitalized(&name(owner)))
        }
    }
}

/// What an individual recent run says: its outcome, trigger and time, then its first error line.
pub struct RunRow<'a> {
    pub text: String,
    /// The colour role of the run's outcome.
    pub tone: Tone,
    /// The first line of what went wrong, for a run that failed.
    pub error: Option<&'a str>,
}

/// The uninstall button, shown only where the person may uninstall the picked flow.
pub struct Uninstall {
    /// The button's words: at rest, while it waits for the confirming
    /// press, and while the uninstall is on its way.
    pub label: &'static str,
    /// The first press was made and the next one within the window
    /// uninstalls.
    pub armed: bool,
    /// What uninstalling does to the flow and its history.
    pub hint: Cow<'static, str>,
    /// Whether a press counts: not while the flow's computer doesn't say how
    /// the flow stands now.
    pub enabled: bool,
}

impl Uninstall {
    /// The button as every pane but the one that took the first press shows
    /// it: at rest. Only that pane, in that window, takes the confirming
    /// press, so another window showing the same flow never offers it.
    pub fn at_rest(self) -> Self {
        Self {
            label: if self.armed { UNINSTALL } else { self.label },
            armed: false,
            ..self
        }
    }
}

const UNINSTALL: &str = "Uninstall";

/// One module a flow may call, as a line the person can open.
pub struct ModuleCalls {
    /// The module's id, which keeps its line open or closed.
    pub module: String,
    /// The module's name and how many operations: "Agent coordination: 3
    /// operations".
    pub summary: String,
    /// The operations' own names, shown only while the line is open.
    pub operations: String,
    pub open: bool,
}

/// One section of the picked flow, in drawing order after its title and purpose.
pub enum Section<'a> {
    /// Prose supplied by the flow's author, shown literally and separately from app text.
    Author {
        field: &'static str,
        title: &'static str,
        attribution: &'static str,
        text: &'a str,
    },
    /// A long value the flow was set up with, shown literally under the name
    /// that its template gives it: what a reminder says.
    Value {
        name: String,
        words: String,
    },
    Facts(Vec<Fact>),
    OverReason(&'a str),
    Notice(Notice<'a>),
    /// A caption over one sentence naming operations or destinations.
    Text {
        id: &'static str,
        title: &'static str,
        text: String,
    },
    /// The modules a flow may call, one line each.
    Calls {
        title: &'static str,
        modules: Vec<ModuleCalls>,
    },
    Runs {
        title: &'static str,
        rows: Vec<RunRow<'a>>,
        empty: Option<&'static str>,
    },
    Installs {
        title: &'static str,
        rows: Vec<String>,
    },
    Toggle(ToggleControl),
    Uninstall(Uninstall),
    /// Why the flow can't be uninstalled here, where the Uninstall button
    /// would be: the module that keeps it in place would put it back.
    Kept(String),
    /// Why the buttons are off: the flow's computer isn't answering.
    Behind(String),
    /// What the person has to do on the flow's own computer.
    DoThere(String),
    ActionFailed(&'a str),
    PersonaSwitch(PersonaSwitch),
}

/// The picked flow's heading and full scrolling body, the same form at every size.
pub struct DetailView<'a> {
    /// The flow the uninstall button would act on and whose details were read.
    pub flow: &'a Flow,
    pub title: Cow<'a, str>,
    pub small_title: bool,
    /// Which computer the flow runs on, "On Reef", once several are paired.
    pub on: Option<String>,
    pub purpose: Option<&'a str>,
    pub sections: Vec<Section<'a>>,
    /// The first moment a key these details ask for can no longer be added,
    /// in milliseconds since the Unix epoch: they read differently from then
    /// on, whatever else happens.
    pub key_deadline: Option<i64>,
}

/// The clocks the details are drawn by.
#[derive(Clone, Copy)]
pub struct Clocks {
    /// The model's clock, which moves once a minute and words how long ago
    /// something was.
    pub now: i64,
    /// The app's own clock in milliseconds since the Unix epoch, which ends
    /// the time a key can be added in.
    pub app: i64,
    pub instant: Instant,
    pub zone: Zone,
}

/// Whether this flow's uninstall is awaiting the confirming press.
pub fn armed(held: &Flows, flow: &Flow, now: Instant) -> bool {
    held.armed
        .as_ref()
        .is_some_and(|(id, at)| *id == flow.id && now.duration_since(*at) < ARMED_FOR)
}

/// The picked flow to draw, or why there is nothing to pick yet. The overview
/// supplies the heading and facts even while the details read is pending or failed.
/// `modules` names the modules a flow may call, as the daemon's catalog does.
/// One clock, `now`, serves both parts of [`Clocks`].
pub fn details<'a>(
    held: &'a Flows,
    selection: Selection<'_>,
    model: &Model,
    modules: &ModuleNames,
    now: i64,
    instant: Instant,
    zone: Zone,
) -> Result<DetailView<'a>, Notice<'a>> {
    let clocks = Clocks {
        now,
        app: now,
        instant,
        zone,
    };
    details_at(held, selection, model, modules, clocks)
}

/// [`details`] with each clock given on its own.
pub fn details_at<'a>(
    held: &'a Flows,
    selection: Selection<'_>,
    model: &Model,
    modules: &ModuleNames,
    clocks: Clocks,
) -> Result<DetailView<'a>, Notice<'a>> {
    details_over(
        held,
        &Sources::here(held),
        selection,
        model,
        modules,
        clocks,
    )
}

/// [`details_at`] for a pick among the flows of `sources`. `place` is this
/// computer's store, which holds the scope and the pick.
pub fn details_over<'a>(
    place: &Flows,
    sources: &Sources<'a>,
    selection: Selection<'_>,
    model: &Model,
    modules: &ModuleNames,
    clocks: Clocks,
) -> Result<DetailView<'a>, Notice<'a>> {
    let Clocks {
        now, instant, zone, ..
    } = clocks;
    if sources.read(&place.scope).is_empty() {
        first_notice(sources, &place.scope)?;
    }
    let (source, flow) = picked_over(place, sources, model, selection)
        .ok_or(Notice::Empty("Pick an automation to see it in full."))?;
    let held = source.held;
    let there = source.computer.is_some();
    let on = sources.named.then(|| capitalized(&source.on()));
    let keys = held.keys_needed(&place.scope, &flow.id, clocks.app);
    // A key can only be added on the computer the flow runs on, so nothing
    // here ends with the time for it.
    let key_deadline = keys
        .iter()
        .map(|asked| asked.key.expires_at_ms)
        .min()
        .filter(|_| !there);
    let keys = keys.into_iter().map(|asked| {
        let mut fact = key_fact(asked, None);
        if there {
            fact.key = None;
        }
        fact
    });
    let do_there =
        (there && waits_for_the_person(flow)).then(|| Section::DoThere(do_it_there(source.name)));
    let (title, small_title) = flow_title(held, flow, selection.clock);
    let name = |id: &str| agent_name(model, id);
    let runs = when_words(flow, NameClock { now, zone }, &zone_name(zone), modules);
    if !flow.stored() {
        let mut facts = attempt_facts(flow, runs, model);
        facts.extend(keys);
        return Ok(DetailView {
            flow,
            title,
            small_title,
            on,
            purpose: purpose_below(flow),
            sections: std::iter::once(Section::Facts(facts))
                .chain(do_there)
                .collect(),
            key_deadline,
        });
    }
    let full = held.details.get(&flow.id);
    let set = values::values(held, flow, model, selection.clock);
    let restore = restore::row_words(flow, source.computer.map(|_| source.name), model);
    let mut facts = vec![Fact::new(
        "State",
        restore
            .label
            .as_ref()
            .map_or_else(|| state_words_in_full(flow, model), sentences::text),
    )];
    if let Some(update) = update_words(flow) {
        facts.push(Fact::new("Update", update.fact));
    }
    if let Some(package) = flow.display.template.as_deref() {
        let (title, _) = template_title(held, package);
        facts.push(Fact::new("Came from", title.into()));
    } else if flow.display.persona.is_some() {
        // A titled persona is named as a persona, so its title (often
        // "Alfonso") doesn't read as an Alfonso's name. An untitled one
        // keeps the generic words.
        let who = persona_name(flow).map_or_else(
            || "Fonso persona".into(),
            |title| format!("The {title} persona"),
        );
        facts.push(Fact::new("Came from", who));
    } else if let Some(chip) = origin(flow, model, modules, false) {
        facts.push(Fact::new("Came from", chip.label));
    }
    facts.extend(set.lines);
    if let Some(hold) = &flow.hold {
        let words = held_words(hold, source.place());
        facts.push(Fact::new(
            "On hold",
            match hold.since {
                Some(since) => format!("{words} Since {}.", ago_phrase(now, since)),
                None => words,
            },
        ));
    }
    facts.push(Fact::reaches(flow, name));
    facts.extend(runs.map(|runs| Fact::new("Runs", runs)));
    if let Some(at) = ends_at(flow)
        && let Some(time) = when::instant(at, NameClock { now, zone })
    {
        facts.push(Fact::new(
            if at <= model.now { "Ended" } else { "Ends" },
            time,
        ));
    }
    // Without an audience, the reach line already names the owner.
    if let Some(owner) = flow.owner.as_deref().filter(|_| flow.audience.is_some()) {
        facts.push(Fact::owner(owner, name));
    }
    if let Some(version) = flow.version {
        facts.push(Fact::new("Version", version.to_string()));
    }
    if restore.label.is_some() {
        if let Some((Some(by), Some(reason))) = &flow.disabled
            && by == "restore"
        {
            facts.push(Fact::new("Why", reason.clone()));
        }
        for cause in restore.causes {
            facts.push(Fact::new("Why", sentences::text(&cause.text)));
            if let Some(advice) = cause.advice {
                facts.push(Fact::new("What you can do", sentences::text(&advice)));
            }
        }
    } else if let Some((_, Some(reason))) = &flow.disabled
        && reason == MOVED_PENDING_APPROVAL
    {
        // The move is waiting for approval, not a pause requested by the owner.
        facts.push(Fact::new(
            "Why",
            format!("Waits for your approval on {}", source.place()),
        ));
    } else if let Some((Some(by), reason)) = &flow.disabled
        && let Some(otherwise) = match by.as_str() {
            "move" => Some("It stopped when its Fonso moved here"),
            "restore" => Some("It was brought back from a backup"),
            _ => None,
        }
    {
        // Nobody paused it. Automations says in a sentence of its own what the
        // move left it waiting for, or that it stays off after a restore.
        facts.push(Fact::new(
            "Why",
            reason.clone().unwrap_or_else(|| otherwise.into()),
        ));
    } else if flow.paused_on_replacement {
        facts.push(Fact::new(
            "Why",
            format!(
                "This automation paused because {} was replaced.",
                source.place()
            ),
        ));
    } else if let Some((by, reason)) = &flow.disabled {
        facts.push(Fact::new(
            "Paused by",
            pauser(
                by.as_deref().unwrap_or("someone"),
                flow.owner.as_deref().map(name),
            ),
        ));
        // This default reason adds nothing to the line naming who paused it.
        if let Some(reason) = reason
            .as_deref()
            .filter(|reason| *reason != "disabled by request")
        {
            facts.push(Fact::new("Why", reason.to_string()));
        }
    }
    if flow.restore.is_none()
        && let Some(wait) = flow.resume
    {
        facts.push(Fact::new("Resume", attempt::resume_words(wait).into()));
    }
    if !matches!(full, Some(Ok(_))) {
        facts.push(Fact::new("Last run", last_run(flow, now)));
    }
    facts.extend(keys);
    // What sets this copy apart from the others comes before what they share.
    let mut sections: Vec<_> = set
        .long
        .into_iter()
        .map(|(name, words)| Section::Value { name, words })
        .collect();
    if let Some(Ok(full)) = full {
        for (field, title, text) in [
            ("explanation", "What it does", &full.explanation),
            ("changes", "What changed", &full.changes),
        ] {
            if let Some(text) = text {
                sections.push(Section::Author {
                    field,
                    title,
                    attribution: "From the automation’s author",
                    text,
                });
            }
        }
    }
    sections.push(Section::Facts(facts));
    sections.extend(over_words(flow).map(Section::OverReason));
    sections.extend(do_there);
    match full {
        None => sections.push(Section::Notice(Notice::Reading)),
        Some(Err(reason)) => sections.push(Section::Notice(Notice::Failed(reason))),
        Some(Ok(full)) => {
            if !full.ops.is_empty() {
                sections.push(Section::Calls {
                    title: "It may call",
                    modules: calls(held, &flow.id, &full.ops, modules),
                });
            }
            if !full.sinks.is_empty() {
                let mut names: Vec<String> = Vec::new();
                for sink in &full.sinks {
                    let who = sink_name(flow, sink, name);
                    if !names.contains(&who) {
                        names.push(who);
                    }
                }
                sections.push(Section::Text {
                    id: "flow-sinks",
                    title: "Output goes to",
                    text: names.join(", "),
                });
            }
            sections.push(Section::Runs {
                title: "Recent runs",
                rows: full
                    .runs
                    .iter()
                    .take(RECENT_RUNS)
                    .map(|run| run_row(run, zone))
                    .collect(),
                empty: full.runs.is_empty().then_some("No runs yet."),
            });
            if !full.installs.is_empty() {
                let rows =
                    full.installs
                        .iter()
                        .map(|install| {
                            let mut words = vec![
                                format!("Version {}", install.version),
                                if install.keys_failed() {
                                    "not installed".into()
                                } else {
                                    install.state.replace('_', " ")
                                },
                            ];
                            words.extend(install.requested_by.as_deref().map(|by| match by {
                                "operator" => "asked by you".into(),
                                by => format!("asked by {}", name(by)),
                            }));
                            words.extend(install.decided_at.map(|at| {
                                format!("decided {} {}", day(at, zone), clock(at, zone))
                            }));
                            words.join(" · ")
                        })
                        .collect();
                sections.push(Section::Installs {
                    title: "Installs",
                    rows,
                });
            }
        }
    }
    let clock = NameClock { now, zone };
    if let Some(line) = standing_line(source.name, source.standing, clock) {
        sections.push(Section::Behind(line));
    }
    if let Some(mut control) = toggle_control(held, flow) {
        control.enabled &= source.current();
        if control.action == Toggle::Resume
            && let Some(hint) =
                resume_hint(flow, full.and_then(|read| read.as_ref().ok()), model.now)
        {
            control.hint = hint;
        }
        sections.push(Section::Toggle(control));
    }
    if uninstallable(flow) {
        let armed = armed(held, flow, instant);
        let label = if held.uninstalling.as_deref() == Some(flow.id.as_str()) {
            "Uninstalling…"
        } else if armed {
            "Press again to uninstall"
        } else {
            UNINSTALL
        };
        let hint = if flow.audience == Some(Audience::Everyone) {
            format!(
                "It stops for every Fonso on {}. Its history stays.",
                source.place()
            )
        } else {
            format!("It stops running on {}. Its history stays.", source.place())
        };
        sections.push(Section::Uninstall(Uninstall {
            label,
            armed,
            hint: hint.into(),
            enabled: source.current(),
        }));
    } else if let Some(Keeper::Module { module }) = flow.display.managed_by.as_ref()
        && flow.state != "removed"
    {
        sections.push(Section::Kept(format!(
            "{} keeps this automation in place, so it can\u{2019}t be uninstalled here.",
            module_name(modules, module)
        )));
    }
    if let Some((_, reason)) = held.failed.as_ref().filter(|(id, _)| *id == flow.id) {
        sections.push(Section::ActionFailed(reason));
    }
    // Agent Coordination gives a persona's flows on this computer alone.
    if let Some(control) = persona_switch(held, flow, model).filter(|_| !there) {
        sections.push(Section::PersonaSwitch(control));
    }
    Ok(DetailView {
        flow,
        title,
        small_title,
        on,
        purpose: full
            .and_then(|read| read.as_ref().ok())
            .and_then(|details| purpose(&details.flow))
            .or_else(|| purpose_below(flow)),
        sections,
        key_deadline,
    })
}

/// What the overview alone says of a row that stands for an attempt, or may:
/// nothing of a flow that runs, since none is known to be stored. Only a row
/// Basal marks as an attempt says that its version was asked for. `runs` says
/// when it runs, or would.
fn attempt_facts(flow: &Flow, runs: Option<String>, model: &Model) -> Vec<Fact> {
    let name = |id: &str| agent_name(model, id);
    let mut facts = vec![
        Fact::new("State", state_words_in_full(flow, model)),
        Fact::reaches(flow, name),
    ];
    let requested = flow.projected();
    let label = if requested { "Schedule" } else { "Runs" };
    facts.extend(runs.map(|runs| Fact::new(label, runs)));
    if let Some(owner) = flow.owner.as_deref().filter(|_| flow.audience.is_some()) {
        facts.push(Fact::owner(owner, name));
    }
    facts.extend(flow.version.map(|version| {
        if requested {
            Fact::new("Requested", format!("Version {version}"))
        } else {
            Fact::new("Version", version.to_string())
        }
    }));
    facts
}

/// How many of a flow's runs its details list, newest first: a flow that
/// runs every few minutes would otherwise fill the pane with the same line.
const RECENT_RUNS: usize = 5;

/// The modules a flow may call, in the order Basal first names each, by the
/// name the daemon's catalog gives the module, with how many operations.
fn calls(
    held: &Flows,
    flow: &str,
    ops: &[(String, String)],
    names: &ModuleNames,
) -> Vec<ModuleCalls> {
    let mut modules: Vec<(&str, Vec<&str>)> = Vec::new();
    for (module, op) in ops {
        match modules.iter_mut().find(|(id, _)| id == module) {
            Some((_, list)) => list.push(op),
            None => modules.push((module, vec![op])),
        }
    }
    modules
        .into_iter()
        .map(|(module, operations)| {
            let name = module_name(names, module);
            let count = match operations.len() {
                1 => "1 operation".to_owned(),
                n => format!("{n} operations"),
            };
            ModuleCalls {
                summary: format!("{name}: {count}"),
                operations: operations.join(", "),
                open: held
                    .opened_calls
                    .contains(&(flow.to_owned(), module.to_owned())),
                module: module.to_owned(),
            }
        })
        .collect()
}

/// A module's name as the daemon's catalog gives it, else the name this app
/// knows it by, else the module's own name, else words made from its id, as
/// Settings names a module the catalog doesn't.
pub(crate) fn module_name(names: &ModuleNames, module: &str) -> String {
    names
        .display_name(module)
        .or_else(|| crate::module_names::plain(module))
        .or_else(|| names.own_name(module))
        .map_or_else(
            || crate::panes::settings::module_own_name(module),
            str::to_owned,
        )
}

/// Who one of a flow's outputs goes to, by name. Basal can send a template's
/// placeholders here: `$self`, the Alfonso a copy was made for (its owner),
/// and `$audience`, whoever the flow is for ("Every Alfonso", or one
/// Alfonso's name).
fn sink_name(flow: &Flow, sink: &str, name: impl Fn(&str) -> String + Copy) -> String {
    capitalized(&match (sink, flow.owner.as_deref()) {
        (SELF, Some(owner)) => name(owner),
        (SELF | AUDIENCE, _) => reached(flow, name).0,
        (agent, _) => name(agent),
    })
}

fn run_row(run: &Run, zone: Zone) -> RunRow<'_> {
    let tone = match run.outcome.as_str() {
        "succeeded" | "success" | "ok" => Tone::Running,
        "failed" => Tone::Failed,
        _ => Tone::Muted,
    };
    let mut words = vec![capitalized(&run.outcome.replace('_', " "))];
    if !run.trigger.is_empty() {
        words.push(run_trigger(&run.trigger));
    }
    words.extend(
        run.started
            .map(|at| format!("{} {}", day(at, zone), clock(at, zone))),
    );
    RunRow {
        text: words.join(" · "),
        tone,
        error: run.error.as_ref().map(|(_, line)| line.as_str()),
    }
}

/// What started a run, in words: Basal's `schedule`, `event` and `manual`,
/// and any other kind as Basal names it, with spaces for underscores.
fn run_trigger(trigger: &str) -> String {
    match trigger {
        "schedule" => "on schedule".into(),
        "event" => "on an event".into(),
        "manual" => "by hand".into(),
        other => other.replace('_', " "),
    }
}

/// A row that stands for an attempt alone has nothing installed to remove.
/// Older versions of Automations did not list actions; keep the local rule
/// for those rows, which excludes removed and managed flows.
pub fn uninstallable(flow: &Flow) -> bool {
    if !flow.stored() {
        return false;
    }
    if let Some(allowed) = flow.allowed_actions {
        return allowed.uninstall;
    }
    flow.state != "removed"
        && flow.display.managed_by.is_none()
        && match (&flow.audience, &flow.owner) {
            (Some(Audience::Agent(_)), _) | (None, Some(_)) => true,
            (Some(Audience::Everyone), _) => group_key(flow).is_none(),
            _ => false,
        }
}

fn state_words(state: &str) -> String {
    match state {
        "enabled" => "Running".into(),
        "disabled" => "Paused".into(),
        "pending_approval" => first_attempt_words(FirstAttempt::WaitingForApproval).into(),
        "needs_reconcile" => NEEDS_ATTENTION.into(),
        "removed" => "Removed".into(),
        other => other.replace('_', " "),
    }
}

/// How a flow stands, in words, where Prefrontal holding its version counts: a
/// held flow keeps its state but runs nothing, so "Running" would be false.
fn standing(flow: &Flow) -> String {
    if flow.state == "pending_approval" && flow.move_stopped() {
        return "Not running".into();
    }
    if let Some(attempt) = flow.first_attempt() {
        return first_attempt_line(attempt).into();
    }
    if let Some(waits) = flow.resume.and_then(attempt::resume_state) {
        return waits.into();
    }
    match (&flow.hold, flow.state.as_str()) {
        (Some(_), "enabled") => "On hold".into(),
        _ => state_words(&flow.state),
    }
}

/// Why Prefrontal holds a flow, in the words the phone uses too. `place` is
/// the computer the flow runs on: "this computer", or a paired one's name. A
/// reason this app doesn't know says only that the flow isn't running.
fn held_words(hold: &InstallHold, place: &str) -> String {
    match hold.reason.as_str() {
        "catalog_status_stale" => {
            format!("Waiting for {place} to confirm this version. Nothing runs until then.")
        }
        _ => "Not running for now.".into(),
    }
}

/// Who `flow` reaches, as words to follow "Reaches": the Alfonsos it is for,
/// or its owner when it names no audience, with whether it is its owner.
/// `name` names an agent.
fn reached(flow: &Flow, name: impl Fn(&str) -> String) -> (String, bool) {
    match (&flow.audience, &flow.owner) {
        (Some(Audience::Everyone), _) => ("every Fonso".into(), false),
        // Basal can send a template instance's audience as its manifest's
        // placeholder, `$self`, which means the agent the instance was made
        // for: the flow's owner. Newer Basal sends the agent's id instead.
        (Some(Audience::Agent(agent)), Some(owner)) if agent == SELF => (name(owner), false),
        (Some(Audience::Agent(agent)), _) => (name(agent), false),
        (
            Some(Audience::Workspace {
                name: Some(workspace),
                ..
            }),
            _,
        ) => (workspace_words(workspace), false),
        (Some(Audience::Workspace { .. }), _) => ("a workspace".into(), false),
        (Some(Audience::Other(kind)), _) => (kind.replace('_', " "), false),
        (None, Some(owner)) => (name(owner), true),
        (None, None) => ("no one named".into(), false),
    }
}

/// "the Acme workspace", and the word once for a workspace whose own name ends
/// with it.
fn workspace_words(name: &str) -> String {
    let name = name.trim();
    let ends = name.to_lowercase();
    let ends = ends.split_whitespace().next_back() == Some("workspace");
    format!("the {name}{}", if ends { "" } else { " workspace" })
}

/// The one Fonso `flow` reaches, if it reaches one.
fn reached_agent(flow: &Flow) -> Option<&str> {
    match &flow.audience {
        Some(Audience::Agent(agent)) if agent != SELF => Some(agent),
        Some(Audience::Agent(_)) | None => flow.owner.as_deref(),
        Some(_) => None,
    }
}

/// A template's placeholder for the agent its instance was made for.
const SELF: &str = "$self";
/// A template's placeholder for whoever the flow is for, its audience.
const AUDIENCE: &str = "$audience";

/// Who `flow` reaches, for its row, which has no label to say so: "Reaches
/// Abel".
fn reach_line(flow: &Flow, name: impl Fn(&str) -> String) -> String {
    format!("Reaches {}", reached(flow, name).0)
}

/// Who `flow` reaches, beside its details' "Reaches" label. An owner it
/// reaches for want of an audience says so: "Abel, its owner".
fn reach(flow: &Flow, name: impl Fn(&str) -> String) -> String {
    let (who, owner) = reached(flow, name);
    let who = capitalized(&who);
    if owner {
        format!("{who}, its owner")
    } else {
        who
    }
}

/// Who paused a flow, from basal's actor kind: `operator` is the person,
/// `owner` the agent that owns the flow (named as `owner` when known), `auto`
/// basal's protection against a flow that runs in a loop, and `core` Prefrontal
/// withdrawing the flow's approval, grant or agent.
fn pauser(by: &str, owner: Option<String>) -> String {
    match by {
        "operator" => "You".into(),
        "owner" => owner.map_or_else(
            || "Its owner".into(),
            |name| format!("{}, its owner", capitalized(&name)),
        ),
        "auto" => concat!(
            crate::module_name!(BASAL),
            ", which stops an automation that runs in a loop"
        )
        .into(),
        "core" => crate::module_names::PREFRONTAL.into(),
        other => capitalized(&other.replace('_', " ")),
    }
}

/// How `flow` last ran, in words.
fn last_run(flow: &Flow, now: i64) -> String {
    match &flow.last_run {
        Some(run) => format!(
            "Last run {} {}",
            run.outcome.replace('_', " "),
            ago_phrase(now, run.at)
        ),
        None => "No completed runs".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Fonso the fleet doesn't list has no name here, and its id is never
    /// shown for one.
    #[test]
    fn an_unknown_fonso_is_never_shown_by_its_id() {
        let model = Model::sample(0);
        let name = |id: &str| agent_name(&model, id);
        let gone = flow(None, Some("agent_0123456789abcdef"), "enabled");
        assert_eq!(reach_line(&gone, name), "Reaches a Fonso");
        assert_eq!(reach(&gone, name), "A Fonso, its owner");
        assert_eq!(Fact::owner("agent_0123456789abcdef", name).value, "A Fonso");
        for sink in [SELF, AUDIENCE, "agent_0123456789abcdef"] {
            assert_eq!(sink_name(&gone, sink, name), "A Fonso");
        }
        assert_eq!(pauser("owner", Some(name("nobody"))), "A Fonso, its owner");
    }

    /// A module goes by the name people know, also while the catalog names
    /// none.
    #[test]
    fn a_module_is_never_named_by_its_code_name() {
        assert_eq!(
            module_name(&ModuleNames::default(), "cerebellum"),
            "Browser and Computer Use"
        );
        assert_eq!(
            module_name(&ModuleNames::default(), "hide-phones"),
            "Hide phones"
        );
    }

    fn flow(audience: Option<Audience>, owner: Option<&str>, state: &str) -> Flow {
        Flow {
            id: "f".into(),
            title: "F".into(),
            purpose: String::new(),
            state: state.into(),
            over_reason: None,
            trigger: String::new(),
            version: Some(1),
            owner: owner.map(str::to_string),
            audience,
            disabled: None,
            disabled_code: None,
            restore: None,
            paused_on_replacement: false,
            resume: None,
            last_run: None,
            hold: None,
            display: Default::default(),
            allowed_actions: None,
            attempt: Default::default(),
        }
    }

    #[test]
    fn who_a_flow_reaches_and_who_paused_it_read_in_words() {
        let name = |agent: &str| agent.to_uppercase();
        let owned = flow(None, Some("abel"), "disabled");
        assert_eq!(reach_line(&owned, name), "Reaches ABEL");
        assert_eq!(reach(&owned, name), "ABEL, its owner");
        let instance = flow(
            Some(Audience::Agent("$self".into())),
            Some("mae"),
            "enabled",
        );
        assert_eq!(reach_line(&instance, name), "Reaches MAE");
        assert_eq!(reach(&instance, name), "MAE");
        let everyone = flow(Some(Audience::Everyone), Some("aft"), "enabled");
        assert_eq!(reach_line(&everyone, name), "Reaches every Fonso");
        assert_eq!(reach(&everyone, name), "Every Fonso");
        let workspace = flow(
            Some(Audience::Workspace {
                id: "w".into(),
                name: Some("Acme".into()),
            }),
            None,
            "enabled",
        );
        assert_eq!(reach(&workspace, name), "The Acme workspace");
        for (called, words) in [
            ("Synthetic workspace", "Reaches the Synthetic workspace"),
            ("Shared Workspace ", "Reaches the Shared Workspace"),
            ("Coworkspace", "Reaches the Coworkspace workspace"),
        ] {
            let mut named = workspace.clone();
            named.audience = Some(Audience::Workspace {
                id: "ws-1".into(),
                name: Some(called.into()),
            });
            assert_eq!(reach_line(&named, name), words);
        }
        let mut unnamed = workspace.clone();
        unnamed.audience = Some(Audience::Workspace {
            id: "ws-1".into(),
            name: None,
        });
        assert_eq!(reach_line(&unnamed, name), "Reaches a workspace");
        assert_eq!(pauser("operator", Some("Abel".into())), "You");
        assert_eq!(pauser("owner", Some("Abel".into())), "Abel, its owner");
        assert_eq!(pauser("owner", None), "Its owner");
        assert_eq!(pauser("core", None), "Agent Coordination");
        assert_eq!(pauser("someone", None), "Someone");
    }

    #[test]
    fn an_agents_flow_an_owned_one_or_one_for_everyone_installed_on_its_own_can_be_uninstalled() {
        assert!(uninstallable(&flow(
            Some(Audience::Agent("a".into())),
            None,
            "enabled"
        )));
        assert!(uninstallable(&flow(None, Some("agent_owner"), "enabled")));
        // A flow for every Alfonso, installed on its own, may be uninstalled
        // too: Basal accepts it, and the person sees it is for everyone.
        let fleet_wide = flow(Some(Audience::Everyone), Some("agent_owner"), "enabled");
        assert!(uninstallable(&fleet_wide), "an automation for everyone");
        let mut copy = fleet_wide.clone();
        copy.display.template = Some("remind-at".into());
        assert!(
            !uninstallable(&copy),
            "a template's copy for everyone wasn't installed on its own"
        );
        let mut persona = fleet_wide;
        persona.display.persona = Some(crate::wire::flows::PersonaFlow {
            package: "board-hygiene".into(),
            id: "alfonso".into(),
            title: None,
            source_kind: "module".into(),
            module: None,
            off: false,
            reason: None,
        });
        assert!(
            !uninstallable(&persona),
            "a persona package's copy for everyone wasn't installed on its own"
        );
        // A persona only approves a copy's version: the copy is its owner's
        // to uninstall until something keeps it in place.
        let mut own = persona.clone();
        own.audience = Some(Audience::Agent("agent_owner".into()));
        assert!(uninstallable(&own), "a Fonso's own copy");
        for keeper in [
            Keeper::Persona {
                persona_id: "alfonso".into(),
                title: Some("Fonso".into()),
            },
            Keeper::Module {
                module: "magic-context".into(),
            },
            Keeper::Unknown,
        ] {
            let mut kept = own.clone();
            kept.display.managed_by = Some(keeper.clone());
            assert!(!uninstallable(&kept), "a copy kept by {keeper:?}");
        }
        assert!(!uninstallable(&flow(
            Some(Audience::Workspace {
                id: "w".into(),
                name: None
            }),
            None,
            "enabled"
        )));
        assert!(
            !uninstallable(&flow(None, None, "enabled")),
            "no audience and no owner"
        );
        assert!(
            !uninstallable(&flow(Some(Audience::Agent("a".into())), None, "removed")),
            "already removed"
        );
    }

    #[test]
    fn a_flow_on_hold_does_not_claim_to_be_running() {
        let reply = serde_json::from_str(include_str!(
            "../../../../fixtures/flows-phone-v1/details-held.json"
        ))
        .unwrap();
        let mut other = crate::wire::flows::details(&reply).unwrap().0.flow;
        if let Some(hold) = other.hold.as_mut() {
            hold.reason = "a_reason_from_later".into();
        }
        assert_eq!(
            other.hold.as_ref().map(|hold| held_words(hold, "Reef")),
            Some("Not running for now.".into())
        );
        assert_eq!(standing(&other), "On hold");
        other.hold = None;
        assert_eq!(standing(&other), "Running");
    }

    #[test]
    fn either_visible_flow_pane_needs_the_overview() {
        assert!(wants_overview(true, false));
        assert!(
            wants_overview(false, true),
            "a details pane alone needs the overview to resolve its pick"
        );
        assert!(!wants_overview(false, false));
    }

    #[test]
    fn panes_distinguish_first_read_failure_and_empty_and_keep_a_good_overview() {
        let mut held = Flows::default();
        let model = Model::sample(0);
        let absent_list = |held: &Flows| {
            list(
                held,
                &model,
                &ModuleNames::default(),
                "",
                NameClock::default(),
            )
            .err()
            .unwrap()
            .words()
            .to_owned()
        };
        let absent_details = |held: &Flows| {
            details(
                held,
                Selection {
                    query: "",
                    alone: true,
                    clock: NameClock::default(),
                },
                &model,
                &ModuleNames::default(),
                0,
                Instant::now(),
                crate::clock::Zone::Local,
            )
            .err()
            .unwrap()
            .words()
            .to_owned()
        };
        assert_eq!(absent_list(&held), "Reading…");
        assert_eq!(absent_details(&held), "Reading…");
        held.apply_list(None, Err("Automations didn’t answer in time.".into()));
        assert_eq!(absent_list(&held), "Automations didn’t answer in time.");
        assert_eq!(absent_details(&held), "Automations didn’t answer in time.");
        held.apply_list(
            None,
            Ok((
                Overview {
                    as_of: 0,
                    flows: vec![],
                    membership_unknown: false,
                    ..Overview::default()
                },
                vec![],
            )),
        );
        held.apply_list(None, Err("Automations didn’t answer in time.".into()));
        let displayed = list(
            &held,
            &model,
            &ModuleNames::default(),
            "",
            NameClock::default(),
        )
        .unwrap();
        assert_eq!(displayed.count, 0);
        assert!(
            matches!(&displayed.items[..], [ListItem::Empty(empty)] if *empty == crate::panes::empty::Empty::new(
                "No automations installed",
                "Automations installed on this computer show here.",
                "No automations are installed on this computer.",
            ))
        );
        assert_eq!(
            absent_details(&held),
            "Pick an automation to see it in full."
        );
    }

    fn titled(title: &str) -> Flow {
        Flow {
            id: "flow-7".into(),
            title: title.into(),
            ..flow(None, None, "enabled")
        }
    }

    fn template_row(name: &str, title: Option<&str>) -> crate::wire::flows::Template {
        crate::wire::flows::Template {
            name: name.into(),
            title: title.map(str::to_owned),
            purpose: None,
            icon: None,
            version: 1,
            copies: None,
            made_by: None,
            params: Vec::new(),
        }
    }

    // Each kind of title a computer check may meet, and what the check says.
    #[test]
    fn a_computer_check_names_a_flow_by_its_safe_title_or_as_the_selected_flow() {
        let held = Flows::default();
        let at = NameClock::default();
        let generic = SELECTED_FLOW;
        let eighty = "é".repeat(80);
        let cases: [(&str, String, &str); 14] = [
            (
                "safe",
                "Morning digest".into(),
                "the automation Morning digest",
            ),
            ("only white space", " \u{a0}  ".into(), generic),
            ("a tab inside", "Morning\tdigest".into(), generic),
            ("a line break inside", "Morning\ndigest".into(), generic),
            (
                "runs of no-break and plain spaces",
                "  Morning \u{a0} \u{a0}digest \u{a0}".into(),
                "the automation Morning digest",
            ),
            ("a control character", "Morning\u{7}digest".into(), generic),
            ("a bidi control", "Morning \u{202e}tsegid".into(), generic),
            (
                "a zero-width space",
                "Morning\u{200b}digest".into(),
                generic,
            ),
            ("a line separator", "Morning\u{2028}digest".into(), generic),
            ("a slash", "Morning/digest".into(), generic),
            ("a backslash", "Morning\\digest".into(), generic),
            ("80 scalar values once trimmed", format!("  {eighty} "), ""),
            ("81 scalar values", format!("{eighty}e"), generic),
            ("the hidden id once trimmed", "  flow-7 ".into(), generic),
        ];
        for (case, title, expected) in cases {
            let said = checked_flow(&held, &titled(&title), at);
            if expected.is_empty() {
                assert_eq!(said, format!("the automation {eighty}"), "{case}");
            } else {
                assert_eq!(said, expected, "{case}");
            }
        }
    }

    // The title the details show, not the flow's own, is the one said: a
    // template's title, or Basal's name; the id standing in for a title is
    // never said.
    #[test]
    fn a_computer_check_says_the_displayed_title_and_never_the_id_in_its_place() {
        use crate::wire::flows::{Name, NamePart};
        let mut held = Flows::default();
        held.templates = Some(Ok(vec![template_row("digest", Some("Weekly review"))]));
        let mut copy = titled("raw-title");
        copy.display.template = Some("digest".into());
        let at = NameClock::default();
        assert_eq!(
            checked_flow(&held, &copy, at),
            "the automation Weekly review",
            "the template's title, not the flow's own"
        );
        let mut named = copy.clone();
        named.display.name = Some(Name {
            text: "Standup notes".into(),
            parts: vec![NamePart::Text {
                text: "Standup notes".into(),
            }],
        });
        assert_eq!(
            checked_flow(&held, &named, at),
            "the automation Standup notes"
        );
        // A template this app hasn't read: the details show the id, small.
        let mut unknown = copy.clone();
        unknown.display.template = Some("not-read".into());
        assert!(flow_title(&held, &unknown, at).1);
        assert_eq!(checked_flow(&held, &unknown, at), SELECTED_FLOW);
        // No title at all: the id again.
        assert_eq!(checked_flow(&held, &titled(""), at), SELECTED_FLOW);
    }

    // A name with a time in it reads differently once the day turns, but is
    // made of the same parts, so a check waiting over midnight still holds.
    #[test]
    fn a_title_source_stays_the_same_across_a_day_boundary_but_not_across_a_new_title() {
        use crate::wire::flows::{Name, NamePart};
        let ms = |text| {
            chrono::DateTime::parse_from_rfc3339(text)
                .unwrap()
                .timestamp_millis()
        };
        let held = Flows::default();
        let mut flow = titled("Reminder");
        flow.display.name = Some(Name {
            text: "Remind Alma".into(),
            parts: vec![
                NamePart::Text {
                    text: "Remind Alma at ".into(),
                },
                NamePart::Time {
                    time_ms: ms("2026-12-04T05:00:00Z"),
                },
            ],
        });
        let evening = NameClock {
            now: ms("2026-12-03T23:59:00Z"),
            zone: Zone::Utc,
        };
        let morning = NameClock {
            now: ms("2026-12-04T00:01:00Z"),
            zone: Zone::Utc,
        };
        assert_eq!(
            checked_flow(&held, &flow, evening),
            "the automation Remind Alma at 05:00 tomorrow"
        );
        assert_eq!(
            checked_flow(&held, &flow, morning),
            "the automation Remind Alma at 05:00"
        );
        let mut renamed = flow.clone();
        renamed.display.name.as_mut().unwrap().parts[0] = NamePart::Text {
            text: "Remind Mae at ".into(),
        };
        assert_ne!(title_source(&held, &flow), title_source(&held, &renamed));
        // A template's title is part of the source even though the flow
        // itself is unchanged.
        let mut copy = titled("raw-title");
        copy.display.template = Some("digest".into());
        let mut before = Flows::default();
        before.templates = Some(Ok(vec![template_row("digest", Some("Weekly review"))]));
        let mut after = Flows::default();
        after.templates = Some(Ok(vec![template_row("digest", Some("Daily review"))]));
        assert_ne!(title_source(&before, &copy), title_source(&after, &copy));
    }

    // Every agent whose name the details show is listed once, and no one
    // else: the details' own words name the same ones.
    #[test]
    fn the_alfonsos_named_in_a_flows_details_are_exactly_those_its_words_name() {
        use crate::model::Agent;
        use crate::wire::flows::{Details, Install, Maker};
        let mut held = Flows::default();
        let mut flow = flow(
            Some(Audience::Agent("reached".into())),
            Some("owner"),
            "disabled",
        );
        flow.disabled = Some((Some("owner".into()), None));
        flow.display.made_by = Some(Maker::Agent {
            agent_id: "installer".into(),
        });
        let install = |by: &str| Install {
            version: 1,
            state: "approved".into(),
            requested_by: Some(by.into()),
            requested_at: None,
            decided_at: None,
            approval: None,
            reason: None,
        };
        held.details.insert(
            flow.id.clone(),
            Ok(Details {
                flow: flow.clone(),
                explanation: None,
                changes: None,
                ops: Vec::new(),
                sinks: vec!["$self".into(), "listener".into()],
                installs: vec![install("asker"), install("owner")],
                runs: Vec::new(),
            }),
        );
        let ids = ["installer", "reached", "owner", "listener", "asker"];
        assert_eq!(named_agents(&held, &flow), ids);
        // The details show each of them by name, and no other agent's.
        let mut model = Model::sample(0);
        let sample = model.agents[0].clone();
        for id in ids.iter().chain(&["bystander"]) {
            model.agents.push(Agent {
                id: (*id).into(),
                name: format!("Name of {id}"),
                ..sample.clone()
            });
        }
        let selection = Selection {
            query: "",
            alone: true,
            clock: NameClock::default(),
        };
        held.picked = Some(flow.id.clone());
        held.lists.insert(
            None,
            Ok(Overview {
                flows: vec![flow.clone()],
                ..Overview::default()
            }),
        );
        let Ok(shown) = details(
            &held,
            selection,
            &model,
            &ModuleNames::default(),
            0,
            Instant::now(),
            Zone::Utc,
        ) else {
            panic!("the flow's details are drawn");
        };
        let mut words = String::new();
        for section in &shown.sections {
            match section {
                Section::Facts(facts) => facts.iter().for_each(|fact| words += &fact.value),
                Section::Text { text, .. } => words += text,
                Section::Installs { rows, .. } => rows.iter().for_each(|row| words += row),
                _ => {}
            }
        }
        for id in ids {
            assert!(
                words.contains(&format!("Name of {id}")),
                "{id} is not shown"
            );
        }
        assert!(!words.contains("Name of bystander"));
        // With no audience the owner alone is named, as whom it reaches.
        let owned = super::tests::flow(None, Some("owner"), "enabled");
        assert_eq!(named_agents(&Flows::default(), &owned), ["owner"]);
    }
}
