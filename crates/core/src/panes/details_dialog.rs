//! The rows and actions of the dialog about one Alfonso.

use std::borrow::Cow;

use crate::gate::Operation;
use crate::model::Agent;
use crate::wire::agent_details::{self as wire, Failure, Persona, PersonaSource, Request};
use crate::wire::context::{MemoryPack, MemoryPackState, Meta};
use crate::wire::projects::{PackRead, PackState, presence_refusal, presence_words};
use crate::wire::settings::lifecycle::OperatorPrompt;

mod avatar;
pub mod computer;
pub mod elsewhere;
pub mod flows;
pub mod folder_browser;
pub mod folders;
pub mod harness;
mod identity;
pub mod mail;
mod persona;
pub mod remote_actions;
pub mod remote_archive;
mod retire;
pub mod shown_source;
pub mod window;
pub use avatar::*;
pub use identity::*;
pub use persona::*;
pub use retire::*;

pub const NAME: &str = "Name";
pub const AVATAR: &str = "Avatar";
pub const PERSONA: &str = "Persona";
pub const MEMORY: &str = "Memory";
pub const RENAME: &str = "Rename";
pub const RETIRE: &str = "Retire…";
pub const RETIRE_SUMMARY: &str = "Permanent. It can’t start new sessions, and its name is freed.";
pub const CANCEL: &str = "Cancel";
pub const TRY_AGAIN: &str = "Try again";
pub const UNANSWERED: &str = "The change may not have been made.";
/// For a change that certainly never left this app.
pub const NOT_SENT: &str = "The change wasn\u{2019}t sent.";
pub const NAME_RULES: &str = "1 to 24 characters. No two Fonsos in a workspace share a name.";
pub const NAME_LENGTH: &str = "Enter a name with 1 to 24 characters.";
pub const CONFIRM_HINT: &str = "Save the name";
pub const BACK_HINT: &str = "Back";

pub fn command_words(name: &str) -> String {
    format!("Details of {name}")
}

pub fn retire_title(name: &str) -> String {
    format!("Retire {name}")
}

pub fn persona_title(persona: Option<&Persona>) -> Option<&str> {
    persona.map(|persona| persona.title.as_str())
}

/// What the Persona row says in place of a title. Prefrontal leaves the
/// persona out for a worker, and its releases before the persona picker leave
/// it out for every Alfonso, so the app can't tell "none" from "not
/// reported" and says only what it knows.
pub const PERSONA_NOT_REPORTED: &str = concat!(
    crate::module_name!(PREFRONTAL),
    " doesn’t report a persona for this Fonso."
);

pub fn persona_subtitle(persona: Option<&Persona>) -> Option<Cow<'static, str>> {
    let persona = persona?;
    match &persona.source {
        // The details of a Fonso on a private persona don't call it local.
        _ if persona.is_private() => Some(Cow::Borrowed(LOCAL_PERSONA)),
        PersonaSource::Builtin => Some(Cow::Borrowed("Built in")),
        PersonaSource::Catalog { package, version } => Some(format!("{package} {version}").into()),
        PersonaSource::Local { .. } => Some(Cow::Borrowed(LOCAL_PERSONA)),
        PersonaSource::Unknown => None,
    }
}

/// Where an Alfonso sits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seat {
    Alfonso,
    /// Hired into a project under its head.
    Hire {
        project: String,
    },
    /// Leads its workspace: a workspace head.
    Cto,
}

/// Where an Alfonso sits, in words.
pub fn seat_words(seat: &Seat, workspace: Option<&str>) -> String {
    let workspace = workspace.filter(|name| !name.is_empty());
    match (seat, workspace) {
        (Seat::Hire { project }, _) if !project.is_empty() => format!("Hired into {project}"),
        (Seat::Cto, Some(name)) => format!("Workspace head of {name}"),
        (Seat::Cto, None) => "A workspace head".to_owned(),
        (_, Some(name)) => format!("A Fonso in the {name} workspace"),
        (_, None) => "A Fonso".to_owned(),
    }
}

/// Like the rail's computer chip, only Fonsos and Projects' claim says where
/// an Alfonso lives. With no claim the app names no computer: an unclaimed
/// Alfonso is one no computer has taken yet, and a session seen here
/// doesn't prove it lives here.
pub fn home_computer<'a>(agent: &'a Agent, here: Option<&'a str>) -> Option<&'a str> {
    let place = agent.place.as_ref()?;
    if place.moving.is_some() {
        return None;
    }
    let named_holder = place.holder_name.as_deref().filter(|name| !name.is_empty());
    match place.status.as_str() {
        "held_here" => named_holder.or(here),
        "held_elsewhere" => named_holder,
        _ => None,
    }
}

/// Only actions that need more of the dialog replace its resting rows.
#[derive(Default)]
pub enum Page {
    #[default]
    Rows,
    Identity(Box<IdentityEdit>),
    Persona(Browser),
    /// The Harness row open in place to choose where the Alfonso moves.
    Harness(harness::Chooser),
    /// The Computer row open in place to choose which computer it moves to.
    Computer(computer::Picker),
    /// The Purpose row open in place to change what it is in charge of.
    Purpose(Purpose),
    Retire(Retirement),
    /// The folder picker that adds one of a paired holder's folders to the
    /// Alfonso's project.
    Browse(Box<folders::browse::Picker>),
}

impl Page {
    pub fn escape(&mut self) -> bool {
        if matches!(self, Self::Rows) || matches!(self, Self::Retire(retire) if retire.sent()) {
            return false;
        }
        *self = Self::Rows;
        true
    }
}

/// A read is queued by an opening or a deliberate press, and consumed by poll.
#[derive(Debug, Default, PartialEq, Eq)]
pub enum Reading<T> {
    #[default]
    Queued,
    InFlight,
    Read(T),
    Failed,
}

impl<T> Reading<T> {
    pub fn start(&mut self) -> bool {
        if !matches!(self, Self::Queued) {
            return false;
        }
        *self = Self::InFlight;
        true
    }

    pub fn finish<E>(&mut self, result: Result<T, E>) {
        *self = result.map_or(Self::Failed, Self::Read);
    }

    /// Queues again a read on its way whose answer will never land, such as
    /// one made through a binding that has since been replaced.
    pub fn requeue(&mut self) {
        if matches!(self, Self::InFlight) {
            *self = Self::Queued;
        }
    }
}

pub enum Memory {
    Notice(&'static str),
    Pack {
        words: super::projects::PackWords,
        project: Option<String>,
    },
}

/// What the Memory row says while the pack is read.
pub const READING_PACK: &str = "Reading its project memory pack…";
/// What the Memory row says when the project records no pack and Magic
/// Context, which then picks the pack itself, hasn't said which.
pub const PACK_UNSAID: &str = "Magic Context hasn’t said which memory pack this project uses.";

/// What Magic Context has said of the memory pack an Alfonso's own chat
/// uses. When Entorhinal records no pack for the project, Magic Context
/// still keeps the project's memories, with a pack it picks itself, and only
/// the chat's meta row says which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatPack<'a> {
    /// Its answer hasn't come yet.
    Reading,
    /// It can't be asked, or its answer names no pack for the project.
    Unsaid,
    Said(&'a MemoryPack),
}

impl<'a> ChatPack<'a> {
    /// From the read of the chat's meta row: `None` while that read is still
    /// pending.
    pub fn of(meta: Option<&'a Result<Meta, String>>) -> Self {
        match meta {
            None => Self::Reading,
            Some(Err(_)) => Self::Unsaid,
            Some(Ok(meta)) => meta
                .memory_packs
                .as_ref()
                .and_then(|packs| packs.project.as_ref())
                .map_or(Self::Unsaid, Self::Said),
        }
    }
}

/// The Memory row. `chat` matters only when Entorhinal records no pack for
/// the project.
pub fn memory(
    has_project: bool,
    project: Option<&str>,
    pack: &Reading<PackRead>,
    chat: ChatPack<'_>,
) -> Memory {
    use Memory::Notice;
    const FAILED: &str = "The memory pack can’t be read right now.";
    if !has_project {
        return Notice("This Fonso has no project, so it has no project memory pack.");
    }
    let read = match pack {
        Reading::Queued | Reading::InFlight => return Notice(READING_PACK),
        Reading::Failed => return Notice(FAILED),
        Reading::Read(read) => read,
    };
    if read.state != PackState::Unset {
        return super::projects::pack_words(read).map_or(Notice(FAILED), |words| Memory::Pack {
            words,
            project: project.map(|name| format!("The memory pack of its project, {name}.")),
        });
    }
    let words = match chat {
        ChatPack::Reading => return Notice(READING_PACK),
        ChatPack::Unsaid => None,
        ChatPack::Said(pack) => chat_pack_words(pack),
    };
    words.map_or(Notice(PACK_UNSAID), |words| Memory::Pack {
        words,
        // With no pack set there is no pack to call the project's.
        project: project.map(|name| format!("Its project is {name}.")),
    })
}

/// Magic Context's words for the pack it applies to a project that records
/// none. `None` for a chosen pack it doesn't name.
fn chat_pack_words(pack: &MemoryPack) -> Option<super::projects::PackWords> {
    let words = |title: &str, detail: Option<&str>| super::projects::PackWords {
        title: title.into(),
        detail: detail.map(Into::into),
        note: None,
    };
    Some(match &pack.state {
        MemoryPackState::Chosen => match pack.name.as_deref()? {
            super::projects::SOFTWARE_PACK => words(
                "Built-in memory",
                Some(
                    "Magic Context keeps this project’s memories with its built-in pack for software projects. No other pack is set.",
                ),
            ),
            name => words(name, None),
        },
        MemoryPackState::Unresolved => words(
            "No memory pack for this kind of project",
            Some(
                "Saved memories stay and can be searched. New ones are not saved until a pack for this kind of project is installed.",
            ),
        ),
        // Magic Context asks that a state this app doesn't know be read as a
        // refused pack too, with its reason shown.
        MemoryPackState::Conflict
        | MemoryPackState::Blocked
        | MemoryPackState::Unavailable
        | MemoryPackState::Other(_) => words("No memory pack in use", pack.reason.as_deref()),
    })
}

#[derive(Default)]
pub struct Rename {
    attempt: Option<(String, Request)>,
    sending: bool,
    /// The request on its way repeats one that may have arrived.
    uncertain: bool,
    failure: Option<Failure>,
}

impl Rename {
    fn can_reconcile(&self, current: &str) -> bool {
        self.failure == Some(Failure::Unanswered)
            && self
                .attempt
                .as_ref()
                .is_some_and(|(name, _)| name == current)
    }

    pub fn reconcile(&mut self, current: &str) {
        if self.can_reconcile(current) {
            self.failure = None;
            self.attempt = None;
        }
    }

    pub fn valid(name: &str) -> bool {
        (1..=24).contains(&name.trim().chars().count())
    }

    pub fn enabled(&self, name: &str) -> bool {
        if !Self::valid(name) || self.sending {
            return false;
        }
        !(self
            .attempt
            .as_ref()
            .is_some_and(|(was, _)| was == name.trim())
            && matches!(&self.failure, Some(Failure::Refused(code)) if code == "name_conflict" || code == "invalid_name"))
    }

    pub fn edited(&mut self, name: &str) {
        if !self.sending
            && self
                .attempt
                .as_ref()
                .is_some_and(|(was, _)| was != name.trim())
        {
            // Going back to the old spelling after editing is a new change.
            self.attempt = None;
        }
    }

    pub fn request(
        &self,
        agent: &str,
        name: &str,
        key: impl FnOnce() -> String,
    ) -> Option<(Operation, Request)> {
        if !self.enabled(name) {
            return None;
        }
        let name = name.trim();
        let req = match &self.attempt {
            Some((was, req)) if was == name && self.retries() => req.clone(),
            _ => wire::rename(agent, name, &key()),
        };
        Some((req.operation(), req))
    }

    fn retries(&self) -> bool {
        self.failure.as_ref().is_some_and(Failure::retries)
    }

    pub fn start(&mut self, name: &str, req: Request) {
        self.uncertain = self.failure == Some(Failure::Unanswered)
            && self.attempt.as_ref().is_some_and(|(_, was)| *was == req);
        self.attempt = Some((name.trim().into(), req));
        self.sending = true;
        self.failure = None;
    }

    pub fn finish(
        &mut self,
        req: &Request,
        result: Result<wire::Renamed, Failure>,
    ) -> Option<bool> {
        let (name, sent) = self.attempt.as_ref()?;
        if !self.sending || sent != req {
            return None;
        }
        self.sending = false;
        self.failure = match result {
            Ok(reply) if renamed_as(req, &reply) && reply.agent.name == *name => None,
            Ok(_) => Some(Failure::Unanswered),
            Err(error) => Some(error.after(self.uncertain)),
        };
        Some(self.failure.is_none())
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    pub fn button(&self, name: &str) -> &'static str {
        if self.sending {
            "Renaming…"
        } else if self.retries()
            && self
                .attempt
                .as_ref()
                .is_some_and(|(was, _)| was == name.trim())
        {
            TRY_AGAIN
        } else {
            RENAME
        }
    }

    pub fn note(&self, name: &str) -> (&'static str, bool) {
        if let Some(failed) = &self.failure {
            (refusal(failed, false), true)
        } else if !Self::valid(name) {
            (NAME_LENGTH, true)
        } else {
            (NAME_RULES, false)
        }
    }

    pub fn note_with_prompt(
        &self,
        name: &str,
        prompt: Option<&OperatorPrompt>,
    ) -> (std::borrow::Cow<'static, str>, bool) {
        if let Some(code) = self.failure.as_ref().and_then(Failure::presence_code)
            && let Some(words) = presence_refusal(code, prompt)
        {
            return (words, true);
        }
        let (words, error) = self.note(name);
        (words.into(), error)
    }

    pub fn error_with_prompt(
        &self,
        name: &str,
        prompt: Option<&OperatorPrompt>,
    ) -> Option<Cow<'static, str>> {
        let (words, error) = self.note_with_prompt(name, prompt);
        error.then_some(words)
    }

    /// Whether the last rename was refused because this computer couldn't
    /// ask the person (`operator_presence_unavailable` after `cannot_ask`).
    pub fn cannot_ask(&self) -> bool {
        self.failure.as_ref().is_some_and(Failure::cannot_ask)
    }

    /// Drops that cannot-ask refusal once the service can ask again, leaving
    /// the name typed in the field alone. Returns whether one was dropped.
    pub fn clear_cannot_ask(&mut self) -> bool {
        if !self.cannot_ask() {
            return false;
        }
        self.failure = None;
        true
    }
}

/// The Purpose row while the person changes what the Alfonso is in charge
/// of. One press on Save sends once; after no answer, Save with the same
/// words sends the same request again.
#[derive(Default)]
pub struct Purpose {
    attempt: Option<(String, Request)>,
    sending: bool,
    /// The request on its way repeats one that may have arrived.
    uncertain: bool,
    failure: Option<Failure>,
}

impl Purpose {
    /// What Save sends for `text`, or why it can't. `hire` says whether the
    /// Alfonso reports to a head, whose purpose can't be cleared.
    pub fn request(
        &self,
        agent: &str,
        text: &str,
        hire: bool,
    ) -> Result<(Operation, Request), &'static str> {
        if self.sending {
            return Err(SAVING);
        }
        match &self.attempt {
            Some((was, request)) if was == text && self.retries() => {
                Ok((request.operation(), request.clone()))
            }
            _ => super::hire::purpose_change(agent, text, hire),
        }
    }

    fn retries(&self) -> bool {
        self.failure.as_ref().is_some_and(Failure::retries)
    }

    pub fn start(&mut self, text: &str, request: Request) {
        self.uncertain = self.failure == Some(Failure::Unanswered)
            && self
                .attempt
                .as_ref()
                .is_some_and(|(_, was)| *was == request);
        self.attempt = Some((text.into(), request));
        self.sending = true;
        self.failure = None;
    }

    /// Takes the answer to `request`: the purpose Prefrontal stored, when it
    /// changed it.
    pub fn finish(
        &mut self,
        request: &Request,
        result: Result<crate::wire::hire::PurposeSet, Failure>,
    ) -> Option<Option<String>> {
        let (_, sent) = self.attempt.as_ref()?;
        if !self.sending || sent != request {
            return None;
        }
        self.sending = false;
        match result {
            Ok(set) if set.agent == request.operation().target => Some(set.purpose),
            Ok(_) => {
                self.failure = Some(Failure::Unanswered);
                None
            }
            Err(failure) => {
                self.failure = Some(failure.after(self.uncertain));
                None
            }
        }
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    pub fn button(&self, text: &str) -> &'static str {
        if self.sending {
            SAVING
        } else if self.retries() && self.attempt.as_ref().is_some_and(|(was, _)| was == text) {
            TRY_AGAIN
        } else {
            super::hire::SAVE
        }
    }

    /// The line under the field, and whether it is a refusal.
    pub fn note(&self, agent: &str, text: &str, hire: bool) -> Option<(&'static str, bool)> {
        if let Some(failure) = &self.failure {
            return Some((super::hire::purpose_refusal(failure), true));
        }
        super::hire::purpose_change(agent, text, hire)
            .err()
            .map(|why| (why, true))
    }
}

const SAVING: &str = "Saving\u{2026}";

pub fn refusal(failed: &Failure, prefrontal: bool) -> &'static str {
    let code: &str = match failed {
        Failure::CannotAsk => crate::wire::projects::PRESENCE_UNAVAILABLE,
        Failure::Refused(code) => code.as_str(),
        Failure::Unanswered => return UNANSWERED,
        Failure::Unsent => return NOT_SENT,
    };
    if !prefrontal && let Some(words) = presence_words(code) {
        return words;
    }
    match (prefrontal, code) {
        (false, "name_conflict") => "Another Fonso in this workspace already has that name.",
        (false, "invalid_name") => "That name isn’t allowed. Enter a different name.",
        (false, "unknown_agent") => "This Fonso couldn’t be found.",
        (false, "gone") => "This Fonso has already been retired.",
        (false, "has_reports") => {
            "Other heads report to this Fonso, so nothing was changed. Change that first, at Place in their details."
        }
        (false, "write_not_permitted") => "This change isn’t allowed from here.",
        (false, "operator_approval_stale") => {
            "Something changed in the meantime. Check it and try again."
        }
        (true, "invalid_request") => "When to change the persona wasn’t accepted.",
        (true, "hire_in_progress") => "This Fonso is still being set up. Try again in a moment.",
        (true, _) if persona::needs_saved_check(failed) => persona::CHECKING_SAVED_PERSONA,
        (true, _) => persona::PERSONA_UNCHANGED,
        (false, _) => concat!(
            crate::module_name!(ENTORHINAL),
            " refused the change, so nothing was changed."
        ),
    }
}

#[cfg(test)]
mod tests;
pub use crate::details_calls::destinations;
