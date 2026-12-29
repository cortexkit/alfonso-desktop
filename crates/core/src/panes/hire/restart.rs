//! Only the person's choices survive a restart. In particular a saved draft
//! is not a request, a validated list of choices, or permission to hire.

use super::{Form, HARNESSES, NewAvatar, PersonaSource, Selection, WantedModel, start};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choices {
    /// A draft can be saved before the computer lists its programs. Do not
    /// turn the placeholder index into a person's choice on the next launch.
    harness: Option<String>,
    model: Option<Selection>,
    persona: Option<(String, PersonaSource)>,
    folder: Option<String>,
    avatar: Option<(String, Vec<u8>, Option<u32>)>,
}

impl Form {
    pub fn choices_for_restart(&self) -> Choices {
        Choices {
            harness: (!self.waiting_for_program()).then(|| self.harness().into()),
            model: self.model().or_else(|| match &self.wanted_model {
                Some(WantedModel::Held(model)) => Some(model.clone()),
                _ => None,
            }),
            persona: self
                .persona()
                .map(|one| (one.persona.id.clone(), one.persona.source.clone()))
                .or_else(|| self.kept_persona.clone().filter(|_| self.restoring_persona)),
            folder: self.start.picked_folder(),
            avatar: self
                .avatar
                .as_ref()
                .map(|a| (a.kind.clone(), a.genome.to_vec(), a.version)),
        }
    }

    /// Start with empty lists. The normal readers check the model, folder and
    /// persona by identity, not by their old row numbers or display names.
    pub fn resume_choices(&mut self, saved: Choices) -> bool {
        if let Some(name) = saved.harness {
            let Some(index) = HARNESSES.iter().position(|h| *h == name) else {
                return false;
            };
            self.harness = index;
            self.program = super::Program::Chosen;
        } else if saved.model.is_some() {
            return false;
        } else {
            self.program = super::Program::Waiting;
        }
        self.model = None;
        self.recommend_effort = false;
        self.wanted_model = saved.model.map(WantedModel::Held);
        self.kept_persona = saved.persona;
        self.restoring_persona = self.kept_persona.is_some();
        // A choice on a paired computer is not a proposal's frozen folder.
        // Keep it while the remote list is unread. Never seed the choice
        // from the local computer's list or fall back if the folder is gone.
        let folders = if self.paired.is_some() {
            &super::Folders::Unread
        } else {
            &self.place.folders
        };
        self.start = start::Start::new(saved.folder.as_deref(), folders);
        self.avatar = saved.avatar.map(|(kind, genome, version)| NewAvatar {
            kind,
            genome: genome.into(),
            version,
        });
        true
    }
}
