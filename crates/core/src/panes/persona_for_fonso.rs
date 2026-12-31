//! Draft and write rules for changing the instructions of one Fonso.

use serde_json::{Value, json};
use subc_client_rs::{CallError, CatalogList};
use subc_protocol::manifest::ProviderRole;

use crate::gate::Operation;
use crate::wire::agent_details::{self, Apply, Persona, PersonaChanged, PersonaSource, Request};
use crate::wire::persona_authoring::private::{
    self as private, Content, Edit, EditDraft, Fork, Installed, InstalledSelection, KeptVersion,
    PackageKind, PersonaList, Receipt, RequestKey, SaveForAgent, Write,
};
use crate::wire::persona_authoring::{Digest, ExactVersion, Failure, PackageName, SLUG_MAX, Slug};
use crate::wire::{Op, is_prefrontal};

pub const OPEN: &str = "Change its instructions…";
pub const APPLY: Apply = Apply::NextRefresh;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Together,
    Separate,
}

impl Method {
    pub fn from_offers(offers: impl Fn(Op) -> bool) -> Option<Self> {
        if ![
            Op::CorePersonaRead,
            Op::CorePersonaList,
            Op::CorePersonaRequestStatus,
        ]
        .into_iter()
        .all(&offers)
        {
            return None;
        }
        if offers(Op::CorePersonaSaveForAgent) {
            Some(Self::Together)
        } else if offers(Op::CorePersonaSave) && offers(Op::CoreAgentSetPersona) {
            Some(Self::Separate)
        } else {
            None
        }
    }

    pub fn from_catalog(catalog: &CatalogList) -> Option<Self> {
        Self::from_offers(|op| catalog_offers(catalog, op))
    }
}

pub fn catalog_offers(catalog: &CatalogList, op: Op) -> bool {
    catalog
        .modules
        .iter()
        .filter(|module| is_prefrontal(&module.module_id))
        .flat_map(|module| &module.roles)
        .any(|role| {
            matches!(role, ProviderRole::ManagementSurface { operations, .. }
            if operations.iter().any(|entry| entry.name == op.name()))
        })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Installed(PackageName, ExactVersion),
    Private(Slug, Digest),
}

impl Source {
    pub fn of(persona: &Persona) -> Option<Self> {
        match &persona.source {
            PersonaSource::Catalog { package, version } => Some(Self::Installed(
                PackageName::parse(package)?,
                ExactVersion::parse(version)?,
            )),
            PersonaSource::Local { digest } => Some(Self::Private(
                Slug::of_local_name(&persona.id)?,
                Digest::parse(digest.as_deref()?)?,
            )),
            PersonaSource::Builtin | PersonaSource::Unknown => None,
        }
    }

    pub fn params(&self) -> Value {
        match self {
            Self::Installed(name, version) => private::read_original_params(name, version),
            Self::Private(_, digest) => private::read_params(digest),
        }
    }

    pub fn loaded(&self, agent: &str, bytes: Result<&[u8], &CallError>) -> Result<Loaded, Failure> {
        match self {
            Self::Installed(name, version) => Ok(Loaded::Installed {
                name: name.clone(),
                version: version.clone(),
                content: private::read_original_reply(name, version, bytes)?,
            }),
            Self::Private(slug, digest) => {
                let version = private::read_reply(digest, bytes)?;
                if version.base().slug() != slug {
                    return Err(Failure::Malformed);
                }
                let use_by = version.used_by();
                let use_kind = if version.is_latest()
                    && use_by.is_some_and(|used| {
                        used.slots().is_empty()
                            && matches!(used.agents(), [one]
                        if one.agent_id() == agent && one.version() == version.base().version())
                    }) {
                    PrivateUse::OnlyThisFonso
                } else if version.is_latest()
                    && use_by
                        .is_some_and(|used| used.agents().iter().any(|one| one.agent_id() != agent))
                {
                    PrivateUse::Shared
                } else {
                    PrivateUse::CopyWithoutReason
                };
                Ok(Loaded::Private { version, use_kind })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivateUse {
    OnlyThisFonso,
    Shared,
    CopyWithoutReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loaded {
    Installed {
        name: PackageName,
        version: ExactVersion,
        content: Content,
    },
    Private {
        version: KeptVersion,
        use_kind: PrivateUse,
    },
}

impl Loaded {
    fn content(&self) -> &Content {
        match self {
            Self::Installed { content, .. } => content,
            Self::Private { version, .. } => version.base(),
        }
    }

    pub fn title(&self) -> &str {
        self.content().title()
    }

    pub fn prompt(&self) -> &str {
        self.content().prompt()
    }

    pub fn copies(&self) -> bool {
        !matches!(
            self,
            Self::Private {
                use_kind: PrivateUse::OnlyThisFonso,
                ..
            }
        )
    }

    pub fn note(&self, name: &str) -> String {
        let title = self.title();
        match self {
            Self::Private {
                use_kind: PrivateUse::OnlyThisFonso,
                ..
            } => format!("Only {name} uses {title}. Saving changes it."),
            Self::Private {
                use_kind: PrivateUse::CopyWithoutReason,
                ..
            } => format!("{name} gets a copy of its own. {title} stays as it is."),
            _ => format!(
                "{name} uses {title}. Saving creates a private copy for {name}. Other Fonsos keep their instructions."
            ),
        }
    }

    pub fn copy_title(&self, name: &str) -> String {
        format!("{} for {name}", self.title())
    }

    pub fn half_done(&self, name: &str) -> String {
        if self.copies() {
            format!(
                "Saved as {}. {name} still uses {}.",
                self.copy_title(name),
                self.title()
            )
        } else {
            format!("Changes saved. Alfonso couldn’t confirm that {name} uses them yet.")
        }
    }

    pub fn draft_save(
        &self,
        name: &str,
        list: &PersonaList,
        prompt: &str,
        key: RequestKey,
    ) -> Option<Write> {
        if prompt == self.prompt() || !list.is_complete() {
            return None;
        }
        let mut draft = EditDraft::of(self.content());
        draft.prompt = prompt.to_owned();
        if let Self::Private {
            version,
            use_kind: PrivateUse::OnlyThisFonso,
        } = self
        {
            return Edit::new(version.base(), &draft, None, key)
                .ok()
                .map(Write::Edit);
        }
        draft.title = self.copy_title(name);
        let slug = unique_slug(&draft.title, list)?;
        let fork = match self {
            Self::Installed { name, version, .. } => {
                // The exact-version read proved this installation. The save
                // names that same version so the service cannot copy a newer one.
                let selection = InstalledSelection {
                    revision: 0,
                    installed: vec![Installed {
                        name: name.clone(),
                        kind: PackageKind::Persona,
                        version: version.as_str().into(),
                    }],
                };
                Fork::catalog(slug, name.clone(), version.clone(), &selection, None, key).ok()?
            }
            Self::Private { version, .. } => {
                Fork::private(slug, version.base().digest().clone(), None, key)
            }
        };
        fork.changed(self.content(), &draft, None)
            .ok()
            .map(Write::Fork)
    }
}

fn unique_slug(title: &str, list: &PersonaList) -> Option<Slug> {
    let stem = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    // At the length limit the first candidate can already end in “-2”.
    for n in 1..=list.rows().len() + 2 {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        let keep = stem.len().min(SLUG_MAX - suffix.len());
        let slug = Slug::parse(&format!("{}{suffix}", stem[..keep].trim_end_matches('-')))?;
        if list.rows().iter().all(|row| row.slot().slug != slug) {
            return Some(slug);
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Save {
    Together(SaveForAgent),
    Separate { save: Write, agent: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saved {
    Assigned(Receipt),
    NeedsAssignment(Receipt),
}

impl Save {
    pub fn new(method: Method, save: Write, agent: &str) -> Option<Self> {
        match method {
            Method::Together => SaveForAgent::new(save, agent, Some(APPLY)).map(Self::Together),
            Method::Separate => Some(Self::Separate {
                save,
                agent: agent.into(),
            }),
        }
    }

    pub fn call(&self) -> (Op, Value) {
        match self {
            Self::Together(save) => (Op::CorePersonaSaveForAgent, save.params()),
            Self::Separate { save, .. } => (save.op(), save.params()),
        }
    }

    pub fn operation(&self) -> Operation {
        let (op, params) = self.call();
        let choice = match self {
            Self::Together(_) => params,
            Self::Separate { .. } => json!({
                "save": params,
                "assign": {"apply": APPLY.wire(), "persona": "the validated save receipt"},
            }),
        };
        Operation {
            kind: Op::CorePersonaSaveForAgent.name(),
            target: match self {
                Self::Together(save) => save.agent(),
                Self::Separate { agent, .. } => agent,
            }
            .into(),
            choice: String::from_utf8(crate::wire::request(op, &choice).2).expect("JSON is UTF-8"),
        }
    }

    pub fn direct(&self, answer: Result<&[u8], &CallError>) -> Result<Saved, Failure> {
        match self {
            Self::Together(save) => private::save_for_agent_reply(save, answer)
                .map(|saved| Saved::Assigned(saved.receipt)),
            Self::Separate { save, .. } => {
                private::write_reply(save, answer).and_then(|confirmed| match confirmed {
                    private::Confirmed::Saved(receipt) => Ok(Saved::NeedsAssignment(receipt)),
                    private::Confirmed::Deleted(_) => Err(Failure::Malformed),
                })
            }
        }
    }

    pub fn status_params(&self) -> Value {
        match self {
            Self::Together(save) => save.status_params(),
            Self::Separate { save, .. } => private::request_status_params(save),
        }
    }

    pub fn recorded(&self, answer: Result<&[u8], &CallError>) -> Result<Option<Saved>, Failure> {
        match self {
            Self::Together(save) => private::save_for_agent_status_reply(save, answer)
                .map(|saved| saved.map(|saved| Saved::Assigned(saved.receipt))),
            Self::Separate { save, .. } => {
                private::request_status_reply(save, answer).and_then(|recorded| match recorded {
                    private::Recorded::Nothing => Ok(None),
                    private::Recorded::Made(private::Confirmed::Saved(receipt)) => {
                        Ok(Some(Saved::NeedsAssignment(receipt)))
                    }
                    private::Recorded::Made(private::Confirmed::Deleted(_)) => {
                        Err(Failure::Malformed)
                    }
                })
            }
        }
    }
}

pub fn assignment(agent: &str, receipt: &Receipt) -> Request {
    let slot = receipt.slot();
    agent_details::set_persona(
        agent,
        json!({ "package": slot.slug.local_name(), "version": slot.digest.as_str() }),
        APPLY,
    )
}

pub fn assigned(request: &Request, changed: &PersonaChanged) -> bool {
    let selector = &request.params()["persona"];
    changed.agent_id == request.agent()
        && matches!(changed.persona.as_ref(),
        Some(agent_details::PersonaTaken::Private { package, version })
        if selector["package"] == *package && selector["version"] == *version)
}

#[cfg(test)]
mod tests;
