use super::{Operation, Reading, Request, refusal, shown_source::ShownSource, wire};
use crate::panes::private_personas::{self, Follow, Versions};
use wire::{Apply, Failure, Persona, PersonaChoice, PersonaChoices, PersonaSource};

pub const SEARCH: &str = "Search personas";
pub const FROM_CATALOG: &str = "From the catalog";
pub const NO_CATALOG: &str = "The catalog has no personas yet.";
pub const SELECTED: &str = "Selected";
pub(super) const LOCAL_PERSONA: &str = "Not from the catalog";
pub const FAILED_CHOICES: &str = "The personas can't be read right now.";
pub const NO_MATCHES: &str = "No persona here matches.";
/// Only a details reply establishes that the selection took effect. Show a
/// version even if only that part changed, but never a private digest.
pub fn pending_persona(persona: &Persona, versions: &Versions) -> String {
    let name = versions.title(persona);
    match &persona.source {
        PersonaSource::Catalog { version, .. } if !persona.is_private() => {
            format!("Waiting to take effect: {name} {version}")
        }
        _ => format!("Waiting to take effect: {name}"),
    }
}
pub const BROWSE_HINT: &str = "Take it";
pub const CHECKING_SAVED_PERSONA: &str =
    "Agent Coordination couldn’t finish the change. Checking what is saved…";
pub const FAILED_SAVED_PERSONA: &str =
    "Agent Coordination couldn’t finish the change, and what is saved can’t be read right now.";
pub const PERSONA_UNCHANGED: &str =
    "Agent Coordination refused the change, so nothing was changed.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SavedPersona {
    Checking,
    Saved,
    Unread,
}

pub(super) fn needs_saved_check(failure: &Failure) -> bool {
    matches!(failure, Failure::Refused(code) if !matches!(code.as_str(),
        "invalid_request" | "hire_in_progress" | "cannot_ask" | "unknown_persona"
        | private_personas::MISSING | crate::wire::projects::PRESENCE_UNAVAILABLE))
}

/// Keep the list labelled with its source until the editor closes, even
/// if the session moves to another computer.
pub fn persona_computer(source: &ShownSource) -> &str {
    match source {
        ShownSource::Local => "this computer",
        ShownSource::Paired(holder) => holder
            .name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or("the other computer"),
        ShownSource::Unavailable(_) => "the other computer",
    }
}

pub fn apply_words(apply: Apply) -> &'static str {
    match apply {
        Apply::Now => "Change now",
        Apply::NextRefresh => "Change at its next refresh",
    }
}

pub fn browser_title(name: &str) -> String {
    format!("A persona for {name}")
}

pub fn prompt_cost(name: &str) -> String {
    format!(
        "{name} reads its whole prompt again on its next reply after the change. That one reply costs more."
    )
}

pub fn selected_persona(name: &str) -> String {
    format!("Selected for {name}.")
}

pub fn persona_facts(persona: &Persona) -> Vec<(&'static str, &str)> {
    match &persona.source {
        // A built-in persona ships inside CortexKit's own module; this says
        // nothing about who signed a separately installed pack.
        PersonaSource::Builtin => vec![("Publisher", "CortexKit"), ("Source", "Built in")],
        PersonaSource::Catalog { package, version } => {
            vec![("Package", package), ("Version", version)]
        }
        PersonaSource::Local { .. } => vec![("Source", LOCAL_PERSONA)],
        PersonaSource::Unknown => Vec::new(),
    }
}

pub struct ChoiceRow<'a> {
    pub at: usize,
    pub choice: &'a PersonaChoice,
    /// What it is called: a private persona by the title the person gave it.
    pub title: &'a str,
    pub picked: bool,
    /// Why it can't be picked, in place of its description: a private persona
    /// whose newest version can't be told.
    pub why: Option<&'a str>,
}

impl ChoiceRow<'_> {
    pub fn spoken(&self) -> String {
        match (self.choice.current, self.why) {
            (true, _) => format!("{}, {SELECTED}", self.title),
            (false, Some(why)) => format!("{}, {why}", self.title),
            (false, None) => self.title.to_owned(),
        }
    }
}

/// Keeps the persona choices for one opening of Details, even while the
/// picker is closed. A failed early read gets one more chance on entry.
pub struct ChoiceRead {
    read: Reading<PersonaChoices>,
    retry_on_entry: bool,
    /// What is known of the private personas' versions.
    private: Follow,
}

impl Default for ChoiceRead {
    fn default() -> Self {
        Self {
            read: Reading::Queued,
            retry_on_entry: true,
            private: Follow::default(),
        }
    }
}

impl ChoiceRead {
    pub fn due(&self) -> bool {
        self.read == Reading::Queued || self.rereads()
    }

    /// Whether the list held has to be read again, for a version of a private
    /// persona saved since.
    fn rereads(&self) -> bool {
        self.private.due() && matches!(self.read, Reading::Read(_))
    }

    /// Whether the list holds a private persona, whose versions have to be
    /// known.
    pub fn has_private(&self) -> bool {
        matches!(&self.read, Reading::Read(read) if private_personas::any(read))
    }

    /// Whether `versions` is something new to [`ChoiceRead::set_versions`].
    pub fn learns(&self, versions: &Versions) -> bool {
        self.private.versions() != versions
    }

    /// Takes what is known of the private personas' versions; false when that
    /// is nothing new.
    pub fn set_versions(&mut self, versions: Versions) -> bool {
        let read = match &self.read {
            Reading::Read(read) => Some(read),
            _ => None,
        };
        self.private.set(versions, read)
    }

    /// Whether the list held is being read again, or has to be.
    pub fn rereading(&self) -> bool {
        self.private.rereading() && matches!(self.read, Reading::Read(_))
    }

    /// Has the list read again after the refusal `failure` of a change, when
    /// that says the persona isn't what the list says.
    pub fn refused(&mut self, failure: &Failure) {
        if matches!(failure, Failure::Refused(code) if code == private_personas::MISSING) {
            self.private.ask_again();
        }
    }

    pub fn start(&mut self, picker_open: bool) -> bool {
        if self.rereads() {
            self.private.start();
            return true;
        }
        if !self.read.start() {
            return false;
        }
        self.retry_on_entry &= !picker_open;
        true
    }

    /// Takes a read's answer. One that reads the list again and fails leaves
    /// it as it is.
    pub fn finish(&mut self, result: Result<PersonaChoices, Failure>) {
        let again = self.private.rereading();
        self.private.done();
        if again && result.is_err() && matches!(self.read, Reading::Read(_)) {
            return;
        }
        self.read.finish(result);
        if let Reading::Read(read) = &self.read {
            self.private.check(read);
        }
    }

    /// Queues the read again when its answer will never land.
    pub fn requeue(&mut self) {
        self.read.requeue();
        if self.private.rereading() {
            self.private.done();
            self.private.ask_again();
        }
    }

    pub fn enter(&mut self) -> Browser {
        if self.read == Reading::Failed && self.retry_on_entry {
            self.read = Reading::Queued;
            self.retry_on_entry = false;
        }
        if let Reading::Read(read) = &self.read {
            self.private.opened(read);
        }
        let mut browser = Browser::default();
        match &self.read {
            Reading::Read(_) => drop(browser.follow(self, "")),
            Reading::InFlight => browser.choices = Reading::InFlight,
            Reading::Failed => browser.choices = Reading::Failed,
            Reading::Queued => {}
        }
        browser
    }
}

/// A row of the browser that the search leaves.
struct Shown {
    at: usize,
    /// Why it can't be picked.
    why: Option<std::borrow::Cow<'static, str>>,
}

#[derive(Default)]
pub struct Browser {
    pub choices: Reading<PersonaChoices>,
    /// What the private personas' versions are, and whether they are read
    /// again, as last followed.
    versions: Versions,
    rereading: bool,
    /// The private personas' rows, one for each, among the choices.
    private: Vec<private_personas::Row>,
    shown: Vec<Shown>,
    picked: Option<usize>,
    /// The persona that was picked and has no row now: its newest version is
    /// still to be read, or it is gone. Nothing else is picked in its place.
    lost: Option<PersonaChoice>,
    sending: Option<Apply>,
    /// The change on its way repeats one that may have arrived.
    uncertain: bool,
    failure: Option<(Apply, Failure)>,
    saved: Option<(Apply, SavedPersona)>,
    unchanged: Option<Apply>,
}

impl Browser {
    /// Keep a receipt’s private persona selected once the choices arrive.
    /// Until it appears, retain the missing choice instead of selecting another.
    pub fn select_saved(
        &mut self,
        slot: &crate::wire::persona_authoring::SlotReference,
        title: &str,
    ) {
        let name = slot.slug.local_name();
        let digest = slot.digest.as_str();
        self.picked = None;
        self.lost = Some(PersonaChoice {
            persona: Persona {
                id: name,
                title: title.to_owned(),
                source: PersonaSource::Local {
                    digest: Some(digest.to_owned()),
                },
            },
            description: String::new(),
            current: false,
            selectable: false,
            is_default: None,
            latest: None,
            selector: None,
        });
    }

    pub fn finish_read(&mut self, result: Result<PersonaChoices, Failure>, query: &str) {
        self.choices.finish(result);
        let mut known = Follow::default();
        known.set(self.versions.clone(), None);
        self.private = known.rows(self.list());
        // A saved choice can arrive before the list. When the read doesn’t
        // offer it yet, don’t fall back to the persona the Fonso already uses.
        self.picked = match &self.lost {
            Some(was) => known.again(self.list(), was).filter(|at| self.has_row(*at)),
            None => self.list().iter().position(|choice| choice.current),
        };
        if self.picked.is_some() {
            self.lost = None;
        }
        self.find(query);
    }

    /// Shows what the dialog holds of the list now: the same choices with
    /// more known of the private ones' versions, or the list read again. The
    /// pick stays on the persona picked, for a private one on its newest
    /// version, or on the exact one the Fonso runs. A change on its way keeps
    /// the list it was sent from until its answer. False when nothing changed.
    pub fn follow(&mut self, held: &ChoiceRead, query: &str) -> bool {
        let Reading::Read(read) = &held.read else {
            return false;
        };
        if !self.trails(held) {
            return false;
        }
        let (versions, rereading) = (held.private.versions(), held.private.rereading());
        let was = self.picked().or(self.lost.as_ref()).cloned();
        self.private = held.private.rows(&read.choices);
        self.choices = Reading::Read(read.clone());
        self.versions = versions.clone();
        self.rereading = rereading;
        self.picked = match &was {
            Some(was) => held
                .private
                .again(&read.choices, was)
                .filter(|at| self.has_row(*at)),
            None => read.choices.iter().position(|choice| choice.current),
        };
        // What was said of a change to another version isn't true of this one.
        if self.picked().map(PersonaChoice::sent) != was.as_ref().map(PersonaChoice::sent) {
            self.clear_result();
        }
        self.lost = was.filter(|_| self.picked.is_none());
        self.find(query);
        true
    }

    /// Whether [`Browser::follow`] would change what is shown, asked first
    /// because a change builds the dialog again.
    pub fn trails(&self, held: &ChoiceRead) -> bool {
        !self.busy()
            && matches!(&held.read, Reading::Read(read)
                if self.versions != *held.private.versions()
                    || self.rereading != held.private.rereading()
                    || !matches!(&self.choices, Reading::Read(shown) if shown == read))
    }

    /// Whether the choice at `at` has a row that can be picked.
    fn has_row(&self, at: usize) -> bool {
        self.list()
            .get(at)
            .is_some_and(|choice| !matches!(choice.persona.source, PersonaSource::Local { .. }))
            || self
                .private
                .iter()
                .any(|row| row.at == at && row.why.is_none())
    }

    /// What stands in place of the persona that was picked and has no row now:
    /// that its versions are being read, or that it is gone from `computer`.
    pub fn lost(&self, computer: &str) -> Option<String> {
        let lost = &self.lost.as_ref()?.persona;
        Some(if self.rereading || self.versions == Versions::Reading {
            private_personas::READING_VERSIONS.into()
        } else {
            let row = self
                .private
                .iter()
                .find(|row| row.why.is_some() && self.list()[row.at].persona.id == lost.id);
            match row.and_then(|row| row.why.as_ref()) {
                Some(why) => why.to_string(),
                None => private_personas::gone(computer),
            }
        })
    }

    /// What `choice` is called.
    pub fn title<'a>(&'a self, choice: &'a PersonaChoice) -> &'a str {
        self.versions.title(&choice.persona)
    }

    fn list(&self) -> &[PersonaChoice] {
        match &self.choices {
            Reading::Read(read) => &read.choices,
            _ => &[],
        }
    }

    pub fn find(&mut self, query: &str) {
        let query = query.to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        self.shown = self
            .list()
            .iter()
            .enumerate()
            .filter_map(|(at, choice)| {
                let local = matches!(choice.persona.source, PersonaSource::Local { .. });
                let row = self.private.iter().find(|row| row.at == at);
                if local && row.is_none() {
                    return None;
                }
                let searchable =
                    format!("{} {}", self.title(choice), choice.description).to_lowercase();
                words
                    .iter()
                    .all(|word| searchable.contains(word))
                    .then(|| Shown {
                        at,
                        why: row.and_then(|row| row.why.clone()),
                    })
            })
            .collect();
        if !self.busy()
            && self.failure.is_none()
            && self.saved.is_none()
            && self.unchanged.is_none()
            && self.lost.is_none()
            && !self.picked.is_some_and(|at| self.can_pick(at))
        {
            let first = self.pickable().next();
            self.picked = first;
        }
    }

    /// The rows shown that can be picked.
    fn pickable(&self) -> impl Iterator<Item = usize> {
        self.shown
            .iter()
            .filter(|row| row.why.is_none())
            .map(|row| row.at)
    }

    fn can_pick(&self, at: usize) -> bool {
        self.pickable().any(|row| row == at)
    }

    pub fn pick(&mut self, at: usize) -> bool {
        if self.busy() || !self.can_pick(at) || self.picked == Some(at) {
            return false;
        }
        self.picked = Some(at);
        self.lost = None;
        self.clear_result();
        true
    }

    pub fn step(&mut self, by: isize) -> Option<usize> {
        let rows: Vec<usize> = self.pickable().collect();
        if rows.is_empty() || self.busy() {
            return None;
        }
        let at = rows
            .iter()
            .position(|&at| self.picked == Some(at))
            .unwrap_or(0);
        let picked = rows[at.saturating_add_signed(by).min(rows.len() - 1)];
        self.pick(picked);
        Some(picked)
    }

    pub fn rows(&self) -> impl Iterator<Item = ChoiceRow<'_>> {
        self.shown.iter().map(|row| {
            let choice = &self.list()[row.at];
            ChoiceRow {
                at: row.at,
                choice,
                title: match row.why {
                    Some(_) => self.versions.name(&choice.persona),
                    None => self.title(choice),
                },
                picked: self.picked == Some(row.at),
                why: row.why.as_deref(),
            }
        })
    }

    pub fn picked(&self) -> Option<&PersonaChoice> {
        self.list().get(self.picked?)
    }

    pub fn actions(&self) -> bool {
        self.picked()
            .is_some_and(|choice| choice.selectable && !choice.current)
    }

    pub fn request(&self, agent: &str, apply: Apply) -> Option<(Operation, Request, Persona)> {
        let allowed = match self.saved {
            Some((sent, SavedPersona::Saved)) => sent == apply,
            None => self.actions(),
            _ => false,
        };
        if self.busy() || !allowed {
            return None;
        }
        let to = self.picked()?;
        let request = wire::set_persona(agent, to.sent()?, apply);
        let to = to.persona.clone();
        Some((request.operation(), request, to))
    }

    pub fn start(&mut self, apply: Apply) {
        // Picking another persona forgets the failure, so this one is of the
        // same persona.
        self.uncertain = self.failure == Some((apply, Failure::Unanswered));
        self.sending = Some(apply);
        self.clear_result();
    }

    pub fn finish(&mut self, result: Result<(), wire::PersonaFailure>) {
        let Some(apply) = self.sending.take() else {
            return;
        };
        match result {
            Err(wire::PersonaFailure::Stored) => self.saved = Some((apply, SavedPersona::Saved)),
            Err(wire::PersonaFailure::Other(failure)) if needs_saved_check(&failure) => {
                self.saved = Some((apply, SavedPersona::Checking));
            }
            Err(wire::PersonaFailure::Other(failure)) => {
                self.failure = Some((apply, failure.after(self.uncertain)));
            }
            Ok(()) => {}
        }
    }

    fn clear_result(&mut self) {
        self.failure = None;
        self.saved = None;
        self.unchanged = None;
    }

    fn busy(&self) -> bool {
        self.sending() || matches!(self.saved, Some((_, SavedPersona::Checking)))
    }

    pub fn saved(&self) -> Option<(Apply, SavedPersona)> {
        self.saved
    }

    pub fn check_saved_again(&mut self) -> bool {
        let Some((apply, SavedPersona::Unread)) = self.saved else {
            return false;
        };
        self.saved = Some((apply, SavedPersona::Checking));
        true
    }

    /// Only a new list with one current choice proves what is stored. The
    /// details row about the running Fonso can still name the previous persona.
    pub fn read_saved(&mut self, result: Result<PersonaChoices, Failure>) -> bool {
        let Some((apply, SavedPersona::Checking)) = self.saved else {
            return false;
        };
        let previous = self
            .list()
            .iter()
            .find(|choice| choice.current)
            .and_then(PersonaChoice::sent);
        let wanted = self.picked().and_then(PersonaChoice::sent);
        let saved = result.ok().and_then(|list| {
            let mut current = list.choices.iter().filter(|choice| choice.current);
            let saved = current.next()?.sent()?;
            current.next().is_none().then_some(saved)
        });
        self.saved = if saved.is_some() && saved == wanted {
            Some((apply, SavedPersona::Saved))
        } else if saved.is_some() && saved == previous {
            self.unchanged = Some(apply);
            None
        } else {
            Some((apply, SavedPersona::Unread))
        };
        true
    }

    pub fn sending(&self) -> bool {
        self.sending.is_some()
    }

    pub fn button(&self, apply: Apply) -> &'static str {
        match (self.sending, self.failure.as_ref()) {
            (Some(sent), _) if sent == apply => "Changing…",
            (_, Some((sent, failure))) if *sent == apply && failure.retries() => super::TRY_AGAIN,
            _ => apply_words(apply),
        }
    }

    pub fn note(&self, apply: Apply, computer: &str) -> Option<String> {
        if self.unchanged == Some(apply) {
            return Some(PERSONA_UNCHANGED.into());
        }
        let (pressed, failed) = self.failure.as_ref()?;
        (*pressed == apply).then(|| match failed {
            Failure::Refused(code) if code == "unknown_persona" => {
                format!("That persona isn't available on {computer}. Pick another.")
            }
            Failure::Refused(code) if code == private_personas::MISSING => {
                private_personas::gone(computer)
            }
            _ => refusal(failed, true).to_owned(),
        })
    }
}
