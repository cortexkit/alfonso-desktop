use super::{Operation, Reading, Request, refusal, shown_source::ShownSource, wire};
use wire::{Apply, Failure, Persona, PersonaChoice, PersonaChoices, PersonaSource};

pub const BROWSER_WIDTH: f32 = 740.;
pub const SEARCH: &str = "Search personas";
pub const FROM_CATALOG: &str = "From the catalog";
pub const NO_CATALOG: &str = "The catalog has no personas yet.";
pub const IN_USE: &str = "In use";
pub(super) const LOCAL_PERSONA: &str = "Written for this workspace";
pub const FAILED_CHOICES: &str = "The personas can't be read right now.";
pub const NO_MATCHES: &str = "No persona here matches.";
pub const NEXT_REFRESH: &str = "It takes this persona at its next refresh.";
pub const BROWSE_HINT: &str = "Take it";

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

pub fn uses_persona(name: &str) -> String {
    format!("{name} uses this persona.")
}

pub fn persona_facts(persona: &Persona) -> Vec<(&'static str, &str)> {
    match &persona.source {
        // A built-in persona ships inside CortexKit's own module; this says
        // nothing about who signed a separately installed pack.
        PersonaSource::Builtin => vec![("Publisher", "CortexKit"), ("Source", "Built in")],
        PersonaSource::Catalog { package, version } => {
            vec![("Package", package), ("Version", version)]
        }
        PersonaSource::Local => vec![("Source", LOCAL_PERSONA)],
        PersonaSource::Unknown => Vec::new(),
    }
}

pub struct ChoiceRow<'a> {
    pub at: usize,
    pub choice: &'a PersonaChoice,
    pub picked: bool,
}

impl ChoiceRow<'_> {
    pub fn spoken(&self) -> String {
        if self.choice.current {
            format!("{}, {IN_USE}", self.choice.persona.title)
        } else {
            self.choice.persona.title.clone()
        }
    }
}

/// Keeps the persona choices for one opening of Details, even while the
/// picker is closed. A failed early read gets one more chance on entry.
pub struct ChoiceRead {
    read: Reading<PersonaChoices>,
    retry_on_entry: bool,
}

impl Default for ChoiceRead {
    fn default() -> Self {
        Self {
            read: Reading::Queued,
            retry_on_entry: true,
        }
    }
}

impl ChoiceRead {
    pub fn due(&self) -> bool {
        self.read == Reading::Queued
    }

    pub fn start(&mut self, picker_open: bool) -> bool {
        if !self.read.start() {
            return false;
        }
        self.retry_on_entry &= !picker_open;
        true
    }

    pub fn finish(&mut self, result: Result<PersonaChoices, Failure>) {
        self.read.finish(result);
    }

    /// Queues the read again when its answer will never land.
    pub fn requeue(&mut self) {
        self.read.requeue();
    }

    pub fn enter(&mut self) -> Browser {
        if self.read == Reading::Failed && self.retry_on_entry {
            self.read = Reading::Queued;
            self.retry_on_entry = false;
        }
        let mut browser = Browser::default();
        match &self.read {
            Reading::Read(read) => browser.finish_read(Ok(read.clone()), ""),
            Reading::InFlight => browser.choices = Reading::InFlight,
            Reading::Failed => browser.choices = Reading::Failed,
            Reading::Queued => {}
        }
        browser
    }
}

#[derive(Default)]
pub struct Browser {
    pub choices: Reading<PersonaChoices>,
    shown: Vec<usize>,
    picked: Option<usize>,
    sending: Option<Apply>,
    /// The change on its way repeats one that may have arrived.
    uncertain: bool,
    failure: Option<(Apply, Failure)>,
}

impl Browser {
    pub fn finish_read(&mut self, result: Result<PersonaChoices, Failure>, query: &str) {
        self.choices.finish(result);
        self.picked = self.list().iter().position(|choice| choice.current);
        self.find(query);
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
                let searchable =
                    format!("{} {}", choice.persona.title, choice.description).to_lowercase();
                words
                    .iter()
                    .all(|word| searchable.contains(word))
                    .then_some(at)
            })
            .collect();
        if self.sending.is_none()
            && self.failure.is_none()
            && !self.picked.is_some_and(|at| self.shown.contains(&at))
        {
            self.picked = self.shown.first().copied();
        }
    }

    pub fn pick(&mut self, at: usize) -> bool {
        if self.sending.is_some() || !self.shown.contains(&at) || self.picked == Some(at) {
            return false;
        }
        self.picked = Some(at);
        self.failure = None;
        true
    }

    pub fn step(&mut self, by: isize) -> Option<usize> {
        if self.shown.is_empty() || self.sending.is_some() {
            return None;
        }
        let at = self
            .shown
            .iter()
            .position(|&at| self.picked == Some(at))
            .unwrap_or(0);
        let next = at.saturating_add_signed(by).min(self.shown.len() - 1);
        let picked = self.shown[next];
        self.pick(picked);
        Some(picked)
    }

    pub fn rows(&self) -> impl Iterator<Item = ChoiceRow<'_>> {
        self.shown.iter().map(|&at| ChoiceRow {
            at,
            choice: &self.list()[at],
            picked: self.picked == Some(at),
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
        if self.sending.is_some() || !self.actions() {
            return None;
        }
        let to = self.picked()?.persona.clone();
        let request = wire::set_persona(agent, &to.id, apply);
        Some((request.operation(), request, to))
    }

    pub fn start(&mut self, apply: Apply) {
        // Picking another persona forgets the failure, so this one is of the
        // same persona.
        self.uncertain = self.failure == Some((apply, Failure::Unanswered));
        self.sending = Some(apply);
        self.failure = None;
    }

    pub fn finish(&mut self, result: Result<(), Failure>) {
        let Some(apply) = self.sending.take() else {
            return;
        };
        self.failure = result
            .err()
            .map(|error| (apply, error.after(self.uncertain)));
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
        let (pressed, failed) = self.failure.as_ref()?;
        (*pressed == apply).then(|| match failed {
            Failure::Refused(code) if code == "unknown_persona" => {
                format!("That persona isn't available on {computer}. Pick another.")
            }
            _ => refusal(failed, true).to_owned(),
        })
    }
}
