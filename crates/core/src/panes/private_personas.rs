//! Which private personas a list to pick a persona from shows, and which one
//! version of each it offers.
//!
//! Agent Coordination's list of personas (`agent.persona_choices`) holds every
//! kept version of each private persona, all under one name. A newer service
//! marks the newest one; an older one doesn't say which it is. This computer's
//! list of private personas (`persona.list`) does say it, tells of a version
//! saved since, and gives each version the title the person wrote. So the hire
//! form and the page that gives a Fonso another persona read both: one row
//! stands for a persona, for its newest version, and the version a Fonso runs
//! keeps a row of its own while it is an older one. A persona whose newest
//! version can't be told, or can't be used yet, is still shown, with the
//! reason, and can't be picked.
//!
//! Only [`Versions::newest_of`] says which version is the newest.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use crate::wire::agent_details::{Persona, PersonaChoice, PersonaChoices, PersonaSource};
use crate::wire::persona_authoring::private::PersonaList;

#[cfg(test)]
pub(crate) mod tests;

/// The place of a private persona's description while its versions are read.
pub const READING_VERSIONS: &str = "Reading its versions\u{2026}";
/// And once they were read in vain.
pub const CANT_TELL: &str = "Alfonso can\u{2019}t tell which of its versions is the newest.";
/// A version that needs something not on its computer yet.
pub const NEEDS_MORE: &str = "It needs something that isn\u{2019}t installed yet.";
/// A version the service didn't name in a way it can be asked for.
pub const UNNAMED: &str = "Alfonso can\u{2019}t tell which version this is.";
/// The persona that was picked is no longer in the list read again.
pub const GONE_HERE: &str = "This persona isn\u{2019}t on this computer any more. Pick another.";
/// The same in a form for a paired computer.
pub const GONE_THERE: &str = "This persona isn\u{2019}t on that computer any more. Pick another.";

/// What Agent Coordination answers when the version asked for isn't kept
/// there: it was deleted since the list was read.
pub const MISSING: &str = "private_persona_missing";

/// A persona that is no longer on `computer` ("this computer", or a paired
/// one's name).
pub fn gone(computer: &str) -> String {
    format!("This persona isn\u{2019}t on {computer} any more. Pick another.")
}

/// Why a paired computer's persona can't be picked from here: only that
/// computer knows which of its versions is the newest.
fn cant_tell_there(computer: Option<&str>) -> String {
    format!(
        "{CANT_TELL} Pick it on {}.",
        computer.unwrap_or("that computer")
    )
}

/// What to call a persona whose title nobody told: a private one by the name
/// in its id, as the person made it, and any other as it was served.
fn untitled(persona: &Persona) -> &str {
    let name = persona.id.strip_prefix("local:persona-");
    match name.filter(|name| !name.is_empty() && persona.title == persona.id) {
        Some(name) => name,
        None => &persona.title,
    }
}

/// What the app knows of the versions of a computer's private personas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Versions {
    /// This computer's list hasn't answered yet.
    #[default]
    Reading,
    /// It couldn't be read.
    Unread,
    /// The personas are a paired computer's, by its name where it is known.
    /// The app doesn't read that computer's list.
    There(Option<String>),
    Known(Known),
}

/// The newest version of each private persona, and every version's title.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// The newest version's digest, by the persona's name.
    newest: BTreeMap<String, String>,
    /// Titles by name and digest.
    titles: BTreeMap<(String, String), String>,
}

impl Known {
    /// What this computer's list says. A name with two newest versions, which
    /// two personas of one name would have, has none that can be told.
    pub fn of(list: &PersonaList) -> Self {
        let mut known = Self::default();
        let mut unclear = BTreeSet::new();
        for row in list.rows() {
            let name = row.slot().slug.local_name();
            let digest = row.slot().digest.as_str().to_owned();
            known
                .titles
                .insert((name.clone(), digest.clone()), row.title().to_owned());
            if row.is_latest() && known.newest.insert(name.clone(), digest).is_some() {
                unclear.insert(name);
            }
        }
        known.newest.retain(|name, _| !unclear.contains(name));
        known
    }

    /// The title of `persona`: its own version's where the list still has
    /// that, then the one it was served with, then its newest version's.
    fn title<'a>(&'a self, persona: &'a Persona) -> Option<&'a str> {
        // An older service serves the name again in the title's place.
        let served = (persona.title != persona.id).then_some(persona.title.as_str());
        persona
            .digest()
            .and_then(|digest| self.titled(&persona.id, digest))
            .or(served)
            .or_else(|| self.titled(&persona.id, self.newest.get(&persona.id)?))
    }

    fn titled(&self, name: &str, digest: &str) -> Option<&str> {
        self.titles
            .get(&(name.to_owned(), digest.to_owned()))
            .map(String::as_str)
            .filter(|title| !title.trim().is_empty())
    }
}

impl Versions {
    /// What `persona` is called: a private persona by the title the person
    /// gave it, where this computer's list has it, and any other persona, or
    /// one this can't be told of, as it was served.
    pub fn title<'a>(&'a self, persona: &'a Persona) -> &'a str {
        match self {
            Self::Known(known) if persona.is_private() => {
                known.title(persona).unwrap_or_else(|| untitled(persona))
            }
            _ => untitled(persona),
        }
    }

    /// What a private persona is called when a row stands for the persona and
    /// not for one version of it: by its newest version's title.
    pub fn name<'a>(&'a self, persona: &'a Persona) -> &'a str {
        match self {
            Self::Known(known) => known
                .newest
                .get(&persona.id)
                .and_then(|digest| known.titled(&persona.id, digest))
                .unwrap_or_else(|| self.title(persona)),
            _ => untitled(persona),
        }
    }

    /// Whether `choices` lacks the newest version of a private persona, as
    /// one read before the person saved that version does.
    fn outdates(&self, choices: &PersonaChoices) -> bool {
        let Self::Known(known) = self else {
            return false;
        };
        known.newest.iter().any(|(name, digest)| {
            !choices
                .choices
                .iter()
                .any(|one| is_version(one, name, digest))
        })
    }

    /// Which of the versions at `kept` in `choices` stands for the persona
    /// `name`: the newest, where that can be told and is among them. The
    /// choices' own mark decides where they have one. While they are read
    /// again for a version saved since (`rereading`) that mark is out of date
    /// for a persona whose newest version they lack.
    fn newest_of(
        &self,
        name: &str,
        choices: &[PersonaChoice],
        kept: &[usize],
        rereading: bool,
    ) -> Option<usize> {
        let listed = match self {
            Self::Known(known) => known.newest.get(name).map(|digest| {
                kept.iter()
                    .copied()
                    .find(|at| choices[*at].persona.digest() == Some(digest))
            }),
            _ => None,
        };
        if rereading && listed == Some(None) {
            return None;
        }
        if kept.iter().any(|at| choices[*at].latest.is_some()) {
            let mut marked = kept
                .iter()
                .copied()
                .filter(|at| choices[*at].latest == Some(true));
            // Two personas of one name have a newest version each.
            return marked.next().filter(|_| marked.next().is_none());
        }
        match listed {
            Some(newest) => newest,
            // With one version kept there is nothing to tell apart.
            _ => (kept.len() == 1).then(|| kept[0]),
        }
    }

    /// Why no version of a persona is offered.
    fn why(&self, rereading: bool) -> Cow<'static, str> {
        match self {
            Self::Reading => READING_VERSIONS.into(),
            _ if rereading => READING_VERSIONS.into(),
            Self::There(computer) => cant_tell_there(computer.as_deref()).into(),
            Self::Unread | Self::Known(_) => CANT_TELL.into(),
        }
    }
}

fn is_local(choice: &PersonaChoice) -> bool {
    matches!(choice.persona.source, PersonaSource::Local { .. })
}

fn is_version(choice: &PersonaChoice, name: &str, digest: &str) -> bool {
    is_local(choice) && choice.persona.id == name && choice.persona.digest() == Some(digest)
}

/// Whether `choices` holds a private persona at all, whose versions the app
/// then has to know.
pub fn any(choices: &PersonaChoices) -> bool {
    choices.choices.iter().any(is_local)
}

/// One row for a private persona among the choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Its place in the choices.
    pub at: usize,
    /// Why it can't be picked: its newest version can't be told, or can't be
    /// used yet. None for one that can be, and for the version in use.
    pub why: Option<Cow<'static, str>>,
}

/// Why the version `choice` can't be used, when it can't.
fn unusable(choice: &PersonaChoice) -> Option<Cow<'static, str>> {
    if choice.selector.is_none() {
        Some(UNNAMED.into())
    } else {
        (!choice.selectable).then(|| NEEDS_MORE.into())
    }
}

/// The places in `choices` of the versions of the private persona `name`.
fn kept_versions(choices: &[PersonaChoice], name: &str) -> Vec<usize> {
    (0..choices.len())
        .filter(|at| is_local(&choices[*at]) && choices[*at].persona.id == name)
        .collect()
}

/// The rows of the private personas in `choices`, in the order they were
/// served.
fn rows(choices: &[PersonaChoice], versions: &Versions, rereading: bool) -> Vec<Row> {
    let mut names: Vec<&str> = Vec::new();
    for choice in choices.iter().filter(|choice| is_local(choice)) {
        if !names.contains(&choice.persona.id.as_str()) {
            names.push(&choice.persona.id);
        }
    }
    let mut rows = Vec::new();
    for name in names {
        let kept = kept_versions(choices, name);
        let used = kept.iter().copied().find(|at| choices[*at].current);
        rows.extend(used.map(|at| Row { at, why: None }));
        let newest = versions.newest_of(name, choices, &kept, rereading);
        match newest {
            Some(at) if Some(at) == used => {}
            Some(at) => rows.push(Row {
                at,
                why: unusable(&choices[at]),
            }),
            None => rows.extend(
                kept.iter()
                    .copied()
                    .find(|at| Some(*at) != used)
                    .map(|at| Row {
                        at,
                        why: Some(versions.why(rereading)),
                    }),
            ),
        }
    }
    rows.sort_by_key(|row| row.at);
    rows
}

/// What a list of personas knows of the private ones in it, and whether that
/// list has to be read again for a version saved since.
#[derive(Debug, Default)]
pub struct Follow {
    versions: Versions,
    reread: Reread,
    /// What was known when the list was last read again for it. A version the
    /// service keeps out of its list is asked for once, not for ever.
    asked_for: Option<Versions>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reread {
    #[default]
    No,
    Due,
    Out,
}

impl Follow {
    pub fn versions(&self) -> &Versions {
        &self.versions
    }

    /// Takes what the app knows now; false when that is nothing new.
    /// `choices` is the list held, if one was read.
    pub fn set(&mut self, versions: Versions, choices: Option<&PersonaChoices>) -> bool {
        if self.versions == versions {
            return false;
        }
        self.versions = versions;
        if let Some(choices) = choices {
            self.check(choices);
        }
        true
    }

    /// Has `choices` read again when it lacks a newest version.
    pub fn check(&mut self, choices: &PersonaChoices) {
        if self.reread == Reread::No
            && self.versions.outdates(choices)
            && self.asked_for.as_ref() != Some(&self.versions)
        {
            self.asked_for = Some(self.versions.clone());
            self.reread = Reread::Due;
        }
    }

    /// The person opened the list: when `choices` still lacks a newest
    /// version, it is asked for once more.
    pub fn opened(&mut self, choices: &PersonaChoices) {
        self.asked_for = None;
        self.check(choices);
    }

    /// Has the list read again whatever is known, as after a refusal that
    /// says it is out of date.
    pub fn ask_again(&mut self) {
        self.reread = Reread::Due;
    }

    /// Whether the list has to be read again now.
    pub fn due(&self) -> bool {
        self.reread == Reread::Due
    }

    /// Whether the list held is being read again, or has to be.
    pub fn rereading(&self) -> bool {
        self.reread != Reread::No
    }

    pub fn start(&mut self) {
        if self.reread == Reread::Due {
            self.reread = Reread::Out;
        }
    }

    /// That read has answered, or will never.
    pub fn done(&mut self) {
        self.reread = Reread::No;
    }

    pub fn rows(&self, choices: &[PersonaChoice]) -> Vec<Row> {
        rows(choices, &self.versions, self.rereading())
    }

    /// Why the version at `at` in `choices`, which is picked, can't be used.
    pub fn why(&self, choices: &[PersonaChoice], at: usize) -> Cow<'static, str> {
        let row = self.rows(choices).into_iter().find(|row| row.at == at);
        row.and_then(|row| row.why)
            .unwrap_or_else(|| self.versions.why(self.rereading()))
    }

    /// Where the persona picked as `held` stands in `choices`, which may be a
    /// newer list or one of which more is known now. A private persona is
    /// followed to the version that stands for it; the one a Fonso runs is
    /// that exact version while the Fonso runs it. None when it is gone.
    pub fn again(&self, choices: &[PersonaChoice], held: &PersonaChoice) -> Option<usize> {
        if !is_local(held) {
            return choices.iter().position(|one| {
                one.persona.id == held.persona.id
                    && std::mem::discriminant(&one.persona.source)
                        == std::mem::discriminant(&held.persona.source)
            });
        }
        let name = &held.persona.id;
        let same = |at: &usize| choices[*at].persona.digest() == held.persona.digest();
        let kept = kept_versions(choices, name);
        if held.current
            && let Some(at) = kept
                .iter()
                .copied()
                .find(|at| choices[*at].current && same(at))
        {
            return Some(at);
        }
        self.versions
            .newest_of(name, choices, &kept, self.rereading())
            // Nothing stands for it yet: the version picked stays, or
            // whichever is left, and can't be sent.
            .or_else(|| kept.iter().copied().find(same))
            .or_else(|| kept.iter().copied().find(|at| !choices[*at].current))
    }
}
