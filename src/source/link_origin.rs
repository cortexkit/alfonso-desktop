//! Which computer a path in someone's words is on. A Fonso, or a quick
//! session, on another of the person's computers names files there, and a
//! file at the same path here is a different one. So before such a path is
//! read or opened, the app asks here whose computer the words come from.

use std::borrow::Cow;

use alfonso_core::history::Document;
use alfonso_core::panes::words::{LinkOrigin, Machine};
use alfonso_core::wire::quick_chat::listed_computer;

use super::Data;
use crate::shown::ShownBy;

/// Another computer than this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OtherComputer {
    /// The name it is shown by, when it has one.
    pub(crate) name: Option<String>,
}

impl OtherComputer {
    /// The file at `path` on it, as the reader is given it.
    pub(crate) fn file(self, path: String) -> Document {
        Document::Elsewhere {
            path,
            computer: self.name,
        }
    }
}

impl Data {
    /// The Fonso's own words, in its own chat.
    pub(crate) fn fonso_words(&self, agent: &str) -> LinkOrigin {
        LinkOrigin {
            chat: self.chat_of(agent),
            agent: Some(agent.to_owned()),
            ..LinkOrigin::default()
        }
    }

    /// The other computer that the words at `origin` come from. None when
    /// that is this computer, or when nothing says it is another. The way to
    /// it need not be open: words read from a computer stay that computer's.
    pub(crate) fn words_elsewhere(&self, origin: &LinkOrigin) -> Option<OtherComputer> {
        if let Some(written_on) = &origin.written_on
            && let Some(place) = self.machine_elsewhere(written_on)
        {
            return place;
        }
        let listed = origin.computer.as_deref();
        listed
            .map(|computer| self.paired(computer))
            .or_else(|| self.fonso_elsewhere(origin.agent.as_deref()?))
            .or_else(|| self.chat_on_another(origin.chat.as_ref()?))
    }

    /// The other computer that `chat` is read from.
    fn chat_on_another(&self, chat: &(String, String)) -> Option<OtherComputer> {
        match listed_computer(chat) {
            Some(owner) => self.session_elsewhere(owner),
            None => self.fonso_elsewhere(self.chat_holder(chat)?),
        }
    }

    /// The other computer that holds the Fonso, also where the app has no
    /// link to that computer and so reads the Fonso's old chat here.
    fn fonso_elsewhere(&self, agent: &str) -> Option<OtherComputer> {
        let computer = self.read_from(agent);
        let place = self.place_of(agent);
        let held = place.filter(|place| place.status == "held_elsewhere");
        if computer.is_none() && held.is_none() {
            return None;
        }
        let paired = computer.and_then(|computer| self.serving_name(agent, Some(computer)));
        let holder = || held.and_then(|_| self.holder_name(agent));
        Some(OtherComputer {
            name: paired.map(Cow::into_owned).or_else(holder),
        })
    }

    /// Whether `machine` is another computer than this one, and which: no
    /// answer at all while nothing tells the two apart.
    fn machine_elsewhere(&self, machine: &Machine) -> Option<Option<OtherComputer>> {
        if self.quick_sessions.is_here(&machine.id)
            || self.project_computers.this_computer() == Some(machine.id.as_str())
        {
            return Some(None);
        }
        let known = self.machines().id_of(&machine.id).is_some()
            || self.quick_sessions.knows_here()
            || self.project_computers.this_computer().is_some();
        known.then(|| {
            Some(OtherComputer {
                name: self.name_of_computer(&machine.id, machine.name.as_deref()),
            })
        })
    }

    /// The other computer that has the quick sessions of `owner`, a
    /// computer's id. Before this computer's own id is known, only a paired
    /// computer's id says that it is another.
    fn session_elsewhere(&self, owner: &str) -> Option<OtherComputer> {
        if self.quick_sessions.is_here(owner) {
            return None;
        }
        let mut entries = self.links.paired_entries().into_iter();
        let entry = entries.find(|entry| entry.box_id == Some(owner));
        if entry.is_none() && !self.quick_sessions.knows_here() {
            return None;
        }
        Some(OtherComputer {
            name: self.name_of_computer(owner, None),
        })
    }

    /// What the computer `id` is called: as a paired one, then as `said`
    /// where its words came with a name, then as its sessions' rows call it.
    fn name_of_computer(&self, id: &str, said: Option<&str>) -> Option<String> {
        let mut entries = self.links.paired_entries().into_iter();
        let entry = entries.find(|entry| entry.box_id == Some(id));
        let paired = entry.and_then(|entry| self.paired(entry.fingerprint).name);
        let rails = ShownBy::peek(&self.quick_session_rails).values();
        let mut rows = rails.flat_map(|rail| rail.rows.iter());
        let listed = || {
            let row = rows.find(|row| row.key.owner.as_str() == id);
            row.map(|row| row.computer.as_str())
        };
        paired.or_else(|| self.machines().label(id, said.or_else(listed)))
    }

    fn paired(&self, fingerprint: &str) -> OtherComputer {
        OtherComputer {
            name: self.known_computer_name(fingerprint),
        }
    }

    /// Whose words the reader's `document` is, for the links in it.
    pub(crate) fn document_origin(&self, document: &Document) -> LinkOrigin {
        LinkOrigin {
            chat: match document {
                Document::File { from, .. } => from.clone(),
                Document::ChatFile { chat, .. } => Some(chat.clone()),
                _ => None,
            },
            computer: self.document_computer(document).map(str::to_owned),
            ..LinkOrigin::default()
        }
    }

    /// `document`, which stands in words from `origin`, as it can be read
    /// here: a file by its path is only ever one on this computer.
    pub(crate) fn readable_here(&self, document: Document, origin: &LinkOrigin) -> Document {
        let Document::File { path, .. } = &document else {
            return document;
        };
        match self.words_elsewhere(origin) {
            Some(other) => other.file(path.clone()),
            None => document,
        }
    }
}
