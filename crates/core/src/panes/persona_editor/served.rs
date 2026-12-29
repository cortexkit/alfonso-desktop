//! Where the editor's Tools, Skills and Flows tabs get the names they show
//! and what their Add pickers offer ([`Inputs`]): Agent Coordination's
//! `agent.configuration` for a new persona (`newPersona`), on the base the
//! editor's persona builds on.
//!
//! An edit and a copy ask the same way as a new persona. What may be added
//! depends only on the base: the answer lists everything on this computer
//! that the base doesn't bring, the persona's own entries among it, and the
//! editor leaves out those it lists already. The answer about a persona
//! itself (`personaId`) is made for hiring: it offers no flows, and its
//! skills carry no commit.
//!
//! One read goes out per opening. When Builds on changes, the names held
//! for the earlier base go and it is read again.
//!
//! Only the answer to the newest read, for the persona followed now, is
//! taken ([`InputsRead::landed`]); an answer for an earlier persona or an
//! earlier read is dropped. A read that fails leaves the names as they
//! were, which is empty: a different persona clears them, and only a failed
//! read is read again, on the person's press ([`InputsRead::retry`]).
//! Nothing is read again by itself.

use super::draft::alfonso_base;
use super::lists::{Inputs, Served, ServedLists};
use crate::panes::persona_template::options::{BaseOption, Inherited};
use crate::wire::agent_configuration::{ForNew, Lists, PersonaOption, Skill, read_for_new};
use crate::wire::persona_authoring::preview::Origin;
use crate::wire::persona_authoring::{Base, GithubSkill};

#[cfg(test)]
#[path = "served_tests.rs"]
mod tests;

/// What the editor reads its names and its offer for: a persona on this
/// base, or on none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About(Option<Base>);

impl About {
    /// What the base it names gives a persona on it: `options`, read for that
    /// base. None for a persona without one. The service doesn't say which
    /// persona declared an option; Fonso base builds on none, so its own
    /// options are its own.
    pub fn inherited(&self, mut options: Vec<BaseOption>) -> Option<Inherited> {
        let base = self.0.clone()?;
        if base == alfonso_base()
            && let Base::Catalog(package) = &base
        {
            for option in &mut options {
                option.from = Some(Origin::Catalog(package.clone()));
            }
        }
        Some(Inherited::new(base, options))
    }

    /// The read's params, as its body carries them.
    fn params(&self) -> serde_json::Value {
        read_for_new(self.0.as_ref()).params().clone()
    }

    /// What a log line calls it.
    pub fn logged(&self) -> String {
        match &self.0 {
            Some(base) => format!("a persona on {}", base.as_str()),
            None => "a persona without a base".into(),
        }
    }
}

/// What the editor reads the names of, for a persona building on
/// `builds_on` as the Overview has it. None while that isn't known: a copy's
/// source or an edit's version is still being read.
pub fn about(builds_on: Option<Option<&Base>>) -> Option<About> {
    builds_on.map(|base| About(base.cloned()))
}

/// What `read` names and offers: the names of every entry it serves, the
/// inherited and the others, and as the offer only the others.
pub fn inputs(read: &ForNew) -> Inputs {
    let of = |lists: &Lists| ServedLists {
        capabilities: lists
            .capabilities
            .iter()
            .map(|row| {
                let fallback;
                let title = if row.title.trim().is_empty() {
                    fallback = crate::panes::persona_config::tool_line(row);
                    if fallback.is_empty() {
                        super::UNKNOWN
                    } else {
                        &fallback
                    }
                } else {
                    &row.title
                };
                served(&row.tag, title, row.summary.as_deref())
            })
            .collect(),
        flows: lists
            .flows
            .iter()
            .map(|row| served(&row.package, &row.title, row.summary.as_deref()))
            .collect(),
        skills: lists.skills.iter().filter_map(skill).collect(),
    };
    let offered = of(&read.other);
    let inherited = of(&read.inherited);
    let mut names = inherited.clone();
    names
        .capabilities
        .extend(offered.capabilities.iter().cloned());
    names.flows.extend(offered.flows.iter().cloned());
    names.skills.extend(offered.skills.iter().cloned());
    Inputs {
        names,
        offered,
        inherited,
        base_options: read.options.iter().map(base_option).collect(),
    }
}

/// An option of the base as the Options tab lists it ([`About::inherited`]
/// says which persona it came from).
fn base_option(option: &PersonaOption) -> BaseOption {
    BaseOption {
        id: option.id.clone(),
        title: option.title.clone(),
        choices: option
            .values
            .iter()
            .map(|choice| choice.title.clone())
            .collect(),
        default: option
            .values
            .iter()
            .find(|choice| choice.id == option.default)
            .map_or_else(|| option.default.clone(), |choice| choice.title.clone()),
        from: None,
    }
}

fn served(id: &str, title: &str, summary: Option<&str>) -> Served {
    Served {
        id: id.to_owned(),
        title: title.to_owned(),
        summary: summary.map(str::to_owned),
        github: None,
        local: false,
    }
}

fn skill(row: &Skill) -> Option<Served> {
    if row.local {
        let name = row.pin.as_ref()?.skill.as_deref()?;
        crate::wire::persona_authoring::FolderSkill::parse(name)?;
        return Some(Served {
            local: true,
            ..served(name, &row.title, row.summary.as_deref())
        });
    }
    let github = row.pin.as_ref().and_then(|pin| {
        let (commit, digest) = (pin.commit.as_ref()?, pin.content_sha256.as_ref()?);
        GithubSkill::new(&row.id, commit, digest).ok()
    });
    Some(Served {
        github,
        ..served(&row.id, &row.title, row.summary.as_deref())
    })
}

/// One read sent: which, and of what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    serial: u64,
    about: About,
}

impl Ticket {
    pub fn about(&self) -> &About {
        &self.about
    }

    /// The read's params, as its body carries them.
    pub fn params(&self) -> serde_json::Value {
        self.about.params()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    /// Not asked for the persona followed now.
    #[default]
    Unread,
    /// Read `serial` is out, with no answer yet.
    Out(u64),
    Read,
    /// The last read failed; nothing goes out until the person asks.
    Failed,
}

/// Where one opening's read of [`Inputs`] stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputsRead {
    /// What is followed, `None` before the editor followed anything.
    about: Option<Option<About>>,
    /// The number of the newest read sent, which alone may land.
    serial: u64,
    state: State,
    /// Whether the persona's last read failed, kept while it is read
    /// again so the failure still shows until an answer comes.
    failed: bool,
}

impl InputsRead {
    /// Whether [`follow`](Self::follow) or [`issue`](Self::issue) would
    /// change anything for `about`, when a read could be sent now or not
    /// (`can_send`). Lets the app look before it writes.
    pub fn due(&self, about: Option<&About>, can_send: bool) -> bool {
        self.about.as_ref().map(Option::as_ref) != Some(about)
            || (can_send && about.is_some() && self.state == State::Unread)
    }

    /// Follows `about`, what the editor is about now. Anything other than
    /// what was followed before drops `inputs` held for that, and any read
    /// still out for it. Returns whether anything changed.
    pub fn follow(&mut self, about: Option<About>, inputs: &mut Inputs) -> bool {
        if self.about.as_ref() == Some(&about) {
            return false;
        }
        if self.about.is_some() {
            *inputs = Inputs::default();
        }
        self.about = Some(about);
        self.state = State::Unread;
        self.failed = false;
        true
    }

    /// The read to send for what is followed now, when one is due.
    pub fn issue(&mut self) -> Option<Ticket> {
        let about = self.about.clone().flatten()?;
        if self.state != State::Unread {
            return None;
        }
        self.serial += 1;
        self.state = State::Out(self.serial);
        Some(Ticket {
            serial: self.serial,
            about,
        })
    }

    /// Takes the answer to `ticket` into `inputs` when it is the newest
    /// read, of the persona followed now. A failure is logged, and leaves
    /// `inputs` as they were. Returns whether the answer was taken.
    pub fn landed(
        &mut self,
        ticket: &Ticket,
        answer: Result<ForNew, String>,
        inputs: &mut Inputs,
    ) -> bool {
        let followed = self.about.as_ref().and_then(Option::as_ref);
        if self.state != State::Out(ticket.serial) || followed != Some(&ticket.about) {
            return false;
        }
        match answer {
            Ok(read) => {
                *inputs = self::inputs(&read);
                self.state = State::Read;
                self.failed = false;
            }
            Err(reason) => {
                log_line!(
                    "persona editor: what {} offers couldn\u{2019}t be read: {reason}",
                    ticket.about.logged()
                );
                self.state = State::Failed;
                self.failed = true;
            }
        }
        true
    }

    /// Whether an answer is still to come, with none that failed before it.
    pub fn reading(&self) -> bool {
        !self.failed && matches!(self.state, State::Unread | State::Out(_))
    }

    /// Whether the read failed, and no answer has come since.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Whether the person may ask for the read again: only after it
    /// failed, and not while that read is out again.
    pub fn can_retry(&self) -> bool {
        self.state == State::Failed
    }

    /// The person asked for the read again; it goes out with the next
    /// poll. Returns whether anything changed.
    pub fn retry(&mut self) -> bool {
        if !self.can_retry() {
            return false;
        }
        self.state = State::Unread;
        true
    }
}
