//! The hire form's persona beyond Prefrontal's choices: a proposal's own
//! persona (from the Catalog, or written by the head) when the form changes
//! a proposal, and the Made of row, which reads what the picked persona
//! would make the Alfonso of.
//!
//! A written persona kept from a proposal keeps its text, digest and changes.
//! The proposal's own Catalog persona must still go through its approval card,
//! which carries the install options. A Catalog persona picked from the list
//! is already installed and can be used without the card. So can a private
//! persona, one made on the computer that hires: it goes by the name and
//! digest of the version the form shows.

use serde_json::Value;

use super::{Folders, Form, Head, Place, Reading, is_private, start};
use crate::wire::agent_configuration::{Configuration, NOT_INSTALLED};
use crate::wire::agent_details::{self, PersonaChoice, PersonaSource};
use crate::wire::hire::{HirePersona, Persona, Placement, Proposed};

/// What the form says while the proposal's own Catalog persona is picked.
/// The form can't send that persona's install choices, so only the card
/// can hire with it.
pub const PROPOSED_CATALOG: &str = "To keep this catalog persona, approve the proposal on its \
                                    card, which installs it. To change the hire here, choose \
                                    another persona.";

/// The Made of row for a persona the head wrote, which has no id to read
/// by until the hire saves it.
pub const COMPOSED_NOT_YET: &str = "This persona\u{2019}s details show once it\u{2019}s hired.";

/// What the form says of a Catalog persona it opened for that isn't on this
/// computer yet: Prefrontal installs it as part of the hire.
pub const COMES_WITH_THE_HIRE: &str = "From the Catalog. It is installed when you hire.";

/// The Made of row's button.
pub const SEE: &str = "See\u{2026}";

/// Which persona the form hires with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonaAt {
    /// The proposal's own persona, one Prefrontal doesn't list among its
    /// choices: from the Catalog, or written by the head.
    Proposal,
    /// One of Prefrontal's choices, by its place in their list.
    Choice(usize),
    /// The Catalog persona the form opened for, while Prefrontal doesn't
    /// list it as installed.
    Asked,
}

/// What the form copies from the proposal it changes.
#[derive(Debug)]
pub(super) struct FromProposal {
    pub(super) ask: String,
    /// The head's own tag, which the hire keeps.
    pub(super) tag: String,
    persona: Persona,
    /// The digest Prefrontal filed a written persona's text under.
    digest: Option<String>,
    /// The head's changes to the persona's own choices, as proposed.
    configuration: Vec<Value>,
    /// The person's picks from a Catalog persona's lists as the card held
    /// them: each list's label, with the labels of its picks.
    picked: Vec<(String, Vec<String>)>,
}

/// One persona's read for the Made of row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    Reading,
    Read(Box<Configuration>),
    /// Why it can't show, in words.
    Unread(String),
}

/// What the Made of row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MadeOf<'a> {
    /// Nothing is picked yet, or its read hasn't answered.
    Reading,
    Read(&'a Configuration),
    /// Why nothing shows, and whether that is a failure.
    Words(&'a str, bool),
}

impl Form {
    /// A private persona must be offered by this computer’s choices before
    /// it can be used. Do not silently substitute the default while waiting.
    pub fn ask_for_private_persona(
        &mut self,
        slot: &crate::wire::persona_authoring::SlotReference,
    ) {
        self.asked_private = Some(slot.slug.local_name());
        self.persona = None;
        self.pick_asked_private();
    }

    pub(super) fn pick_asked_private(&mut self) {
        let Some(name) = &self.asked_private else {
            return;
        };
        let Reading::Read(read) = &self.personas else {
            return;
        };
        self.persona = read
            .choices
            .iter()
            .enumerate()
            .find(|(at, choice)| {
                is_private(choice) && choice.persona.id == *name && self.hireable(*at)
            })
            .map(|(at, _)| PersonaAt::Choice(at));
        self.persona_gone = self.persona.is_none();
        if self.persona.is_some() {
            self.asked_private = None;
        }
    }

    /// Opens the form for the Catalog persona `package`, called `title`. The
    /// installed one is picked when Prefrontal lists it. Until then, and where
    /// it isn't installed, the form names the package all the same: a hire
    /// that names a package installs it when it is missing.
    pub fn ask_for_persona(&mut self, package: &str, title: &str) {
        self.asked = Some(PersonaChoice {
            persona: agent_details::Persona {
                id: package.into(),
                title: title.into(),
                source: PersonaSource::Catalog {
                    package: package.into(),
                    version: String::new(),
                },
            },
            description: COMES_WITH_THE_HIRE.into(),
            current: false,
            is_default: None,
            selectable: true,
            latest: None,
            selector: None,
        });
        self.persona = self.asked_listed().or(Some(PersonaAt::Asked));
    }

    /// The persona the form opened for among Prefrontal's choices, when it is
    /// installed and can be hired with.
    pub(super) fn asked_listed(&self) -> Option<PersonaAt> {
        let asked = &self.asked.as_ref()?.persona.id;
        let super::Reading::Read(list) = &self.personas else {
            return None;
        };
        list.choices
            .iter()
            .position(|choice| {
                super::hireable_persona(choice)
                    && matches!(&choice.persona.source,
                        PersonaSource::Catalog { package, .. } if package == asked)
            })
            .map(PersonaAt::Choice)
    }

    /// The persona the form opened for when it stands apart from Prefrontal's
    /// choices, and whether it is picked.
    pub fn asked_row(&self) -> Option<(&PersonaChoice, bool)> {
        let asked = self.asked.as_ref()?;
        self.asked_listed()
            .is_none()
            .then_some((asked, self.persona == Some(PersonaAt::Asked)))
    }

    /// A form filled from proposal `ask`: its persona, harness, model and
    /// the folder it starts in stand where the head put them, and `picked` holds the picks from a
    /// Catalog persona's lists as the card held them. None when the
    /// proposal's model can't be read.
    pub fn changing(
        place: Place,
        ask: &str,
        proposed: &Proposed,
        picked: Vec<(String, Vec<String>)>,
    ) -> Option<Self> {
        let harness = super::HARNESSES
            .iter()
            .position(|one| *one == proposed.harness)
            .unwrap_or(0);
        Self::from_proposal(place, ask, proposed, picked, harness)
    }

    /// Opens a paired edit without consulting any local place or runner
    /// choices. An unrepresentable proposal cannot become a different hire.
    pub fn changing_paired(
        ask: &str,
        proposed: &Proposed,
        served: &Value,
        picked: Vec<(String, Vec<String>)>,
        proposer: Head,
        computer: Option<&str>,
    ) -> Option<Self> {
        if !proposed.paired_changeable(served) {
            return None;
        }
        let harness = super::HARNESSES
            .iter()
            .position(|one| *one == proposed.harness)?;
        let placement = proposed.placement.clone()?;
        let place = Place {
            head: matches!(placement, Placement::Hire { .. }).then_some(proposer),
            placement: placement.clone(),
            name: String::new(),
            folder: None,
            folders: Folders::Reading,
        };
        let mut form = Self::from_proposal(place, ask, proposed, picked, harness)?;
        form.paired = Some(Box::new(start::PairedStart::new(
            computer,
            placement,
            proposed.start_folder.as_deref(),
        )));
        Some(form)
    }

    fn from_proposal(
        place: Place,
        ask: &str,
        proposed: &Proposed,
        picked: Vec<(String, Vec<String>)>,
        harness: usize,
    ) -> Option<Self> {
        let mut form = Self::new(place, harness, None);
        form.wanted_model = Some(super::WantedModel::Held(proposed.model.clone()?));
        // The folder the proposal froze, kept even when the registry no
        // longer lists it, so the person sees it and chooses again; with
        // none frozen, the project's first folder, as on any hire.
        if form.place.in_project() {
            form.start =
                super::start::Start::new(proposed.start_folder.as_deref(), &form.place.folders);
        }
        if proposed.persona.builtin().is_none() {
            form.persona = Some(PersonaAt::Proposal);
        }
        form.proposal = Some(FromProposal {
            ask: ask.into(),
            tag: proposed.tag.clone(),
            persona: proposed.persona.clone(),
            digest: proposed.persona_digest.clone(),
            configuration: proposed
                .configuration
                .iter()
                .map(|change| change.raw.clone())
                .collect(),
            picked,
        });
        Some(form)
    }

    /// An ID in a proposal can refer to an installed package. The ID and
    /// the package must agree both when picking it and when carrying its
    /// tool choices into the hire. A package object is an install instead.
    pub(super) fn listed_proposal(&self) -> Option<PersonaAt> {
        let id = self.proposal.as_ref()?.persona.builtin()?;
        let super::Reading::Read(list) = &self.personas else {
            return None;
        };
        let mut matches = list
            .choices
            .iter()
            .enumerate()
            .filter(|(_, choice)| choice.persona.id == id);
        let (at, choice) = matches.next()?;
        if matches.next().is_some() || !choice.selectable {
            return None;
        }
        match &choice.persona.source {
            PersonaSource::Builtin if !id.starts_with('@') => Some(PersonaAt::Choice(at)),
            PersonaSource::Catalog { package, .. } if package == id => Some(PersonaAt::Choice(at)),
            _ => None,
        }
    }

    /// Which persona is picked, if any yet.
    pub fn persona_at(&self) -> Option<PersonaAt> {
        self.persona
    }

    /// The proposal's own persona when the form lists it apart from
    /// Prefrontal's choices, and whether it is picked.
    pub fn proposal_row(&self) -> Option<(&Persona, bool)> {
        let from = self.proposal.as_ref()?;
        from.persona
            .builtin()
            .is_none()
            .then_some((&from.persona, self.persona == Some(PersonaAt::Proposal)))
    }

    /// The proposal's own persona, while it is picked.
    pub fn proposal_persona(&self) -> Option<&Persona> {
        self.proposal_row()
            .filter(|(_, picked)| *picked)
            .map(|(persona, _)| persona)
    }

    /// Whether the proposal's own Catalog persona is picked, not one from
    /// the list of installed choices.
    pub fn catalog_picked(&self) -> bool {
        matches!(self.proposal_persona(), Some(Persona::Catalog(_)))
    }

    /// The picks from a Catalog persona's lists, as the card held them,
    /// while that persona is picked.
    pub fn picked_lists(&self) -> &[(String, Vec<String>)] {
        match (&self.proposal, self.catalog_picked()) {
            (Some(from), true) => &from.picked,
            _ => &[],
        }
    }

    /// The persona the hire sends, and the changes to its own choices that
    /// go with it: the proposal's, while its persona is kept.
    pub(super) fn hire_persona(&self) -> Option<(HirePersona, Vec<Value>)> {
        let from = self.proposal.as_ref();
        match self.persona? {
            PersonaAt::Proposal => match &from?.persona {
                Persona::Composed(composed) => Some((
                    HirePersona::Composed {
                        compose: composed.compose.clone(),
                        digest: from?.digest.clone(),
                    },
                    from?.configuration.clone(),
                )),
                // The card handles the proposed package. A built-in persona
                // is picked among the choices instead.
                Persona::Catalog(_) | Persona::Builtin(_) => None,
            },
            PersonaAt::Choice(_) | PersonaAt::Asked => {
                let choice = self.persona()?;
                let persona = &choice.persona;
                if self.listed_proposal() == self.persona {
                    return Some((
                        HirePersona::ById(persona.id.clone()),
                        from?.configuration.clone(),
                    ));
                }
                match &persona.source {
                    PersonaSource::Builtin => {
                        Some((HirePersona::ById(persona.id.clone()), Vec::new()))
                    }
                    PersonaSource::Catalog { package, .. } => Some((
                        HirePersona::Catalog {
                            package: package.clone(),
                        },
                        Vec::new(),
                    )),
                    // By the exact version the form shows. The hire installs
                    // nothing for it: it is on that computer already.
                    PersonaSource::Local { .. } => Some((
                        HirePersona::Private {
                            selector: choice.selector.clone()?,
                        },
                        Vec::new(),
                    )),
                    PersonaSource::Unknown => None,
                }
            }
        }
    }

    /// What the Made of row reads for the persona picked: its id, a Catalog
    /// persona's package, or a private persona's exact version. None for a persona the head wrote, which
    /// has no id before the hire saves it.
    pub fn preview_of(&self) -> Option<String> {
        if let Some(persona) = self.proposal_persona() {
            return match persona {
                Persona::Catalog(package) => Some(package.package.clone()),
                Persona::Builtin(_) | Persona::Composed(_) => None,
            };
        }
        self.persona()
            .and_then(|choice| match &choice.persona.source {
                PersonaSource::Catalog { package, .. } => Some(package.clone()),
                PersonaSource::Local { .. } => choice.slot(),
                _ => Some(choice.persona.id.clone()),
            })
    }

    /// The read the window should start now, once for each persona.
    pub fn preview_due(&self) -> Option<String> {
        self.preview_of()
            .filter(|id| !self.previews.contains_key(id))
    }

    pub fn start_preview(&mut self, id: &str) {
        self.previews.insert(id.to_owned(), Preview::Reading);
    }

    /// Takes the read for persona `id`; false when it changes nothing.
    pub fn finish_preview(&mut self, id: &str, result: Result<Configuration, String>) -> bool {
        let next = match result {
            Ok(read) => Preview::Read(Box::new(read)),
            Err(words) => Preview::Unread(words),
        };
        if self.previews.get(id) == Some(&next) {
            return false;
        }
        self.previews.insert(id.to_owned(), next);
        true
    }

    /// What the Made of row shows for the persona picked.
    pub fn made_of(&self) -> MadeOf<'_> {
        if matches!(self.proposal_persona(), Some(Persona::Composed(_))) {
            return MadeOf::Words(COMPOSED_NOT_YET, false);
        }
        let Some(id) = self.preview_of() else {
            return MadeOf::Reading;
        };
        match self.previews.get(&id) {
            Some(Preview::Read(read)) => MadeOf::Read(read),
            // A Catalog persona not installed yet is no failure.
            Some(Preview::Unread(words)) => MadeOf::Words(words, words != NOT_INSTALLED),
            Some(Preview::Reading) | None => MadeOf::Reading,
        }
    }
}
