//! Saving a private persona and deleting one kept version, by rules that
//! hold without a window: what the review of a new version says changed,
//! who will use it, the confirmation that deletes a private copy, what a
//! refusal because the copy is still in use names, and where a write the
//! person pressed stands until its outcome is known.
//!
//! Every save and deletion goes out through the core opening's one-use
//! reservation ([`crate::panes::persona_authoring`]) and passes the input
//! gate as the one [`operation`] named here. A write whose answer was lost
//! is never sent again. A receipt lookup checks that exact write; while it is
//! still unconfirmed, a new connection asks once more and Check again can ask
//! for another ([`Stage`]).

use crate::gate::Operation;
use crate::panes::persona_authoring::{
    Answered, CheckTicket, Checked, ComputerId, NotEligible, NotReserved, OptionsBlocked,
    WriteTicket,
};
use crate::panes::persona_editor::draft::BUILDS_ON;
use crate::panes::persona_editor::lists::{Served, ServedLists, delivery_words, need_words, widen};
use crate::panes::persona_editor::renewals::base_at;
use crate::phrases::{and_list, capitalized};
use crate::wire::persona_authoring::private::{EditDraft, LoadedBase, PersonaList, UsedBy, Write};
use crate::wire::persona_authoring::{
    Base, Capability, Delivery, Flow, Need, OptionDef, Refusal, Skill, SlotReference,
};

use super::named;

// --- Words ----------------------------------------------------------------------

/// The review's button that sends the new version.
pub const SAVE_NEW_VERSION: &str = "Save new version";
/// The confirmation's button that sends the deletion.
pub const DELETE_VERSION: &str = "Delete version";
pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close";
/// The button that reads again what became of a write whose answer was
/// lost. It only reads.
pub const CHECK_AGAIN: &str = "Check again";
pub const ADDED_TO_INSTRUCTIONS: &str = "Added to instructions";
pub const REMOVED_FROM_INSTRUCTIONS: &str = "Removed from instructions";
pub const TOOLS_CHANGED: &str = "Tools changed";
pub const TITLE_CHANGED: &str = "New title";
pub const SUMMARY_CHANGED: &str = "New summary";
pub const SKILLS_CHANGED: &str = "Skills changed";
pub const FLOWS_CHANGED: &str = "Automations changed";
pub const OPTIONS_CHANGED: &str = "Options changed";
/// What the review says when the new version is the same as the one edited.
pub const NOTHING_CHANGED: &str = "Nothing is changed yet.";
/// How many sentences a section quotes before it only counts the rest.
const QUOTED_MOST: usize = 3;
/// Why a save can't go yet: the name typed isn't one a persona may have.
pub const NO_NAME: &str = "Give the persona a name to save it.";
/// Why a save can't go yet: parts of the persona haven't been read.
pub const NOT_READ: &str =
    "Parts of this persona haven\u{2019}t been read yet, so it can\u{2019}t be saved.";
/// Why a save can't go, or was refused: an option would name other tools.
const KEEPS_TOOLS: &str = "A private persona can\u{2019}t change which tool its messages use.";
/// Why nothing was sent: there is no connection to the computer.
pub const NOT_CONNECTED: &str = "This computer isn\u{2019}t connected, so nothing was sent.";
/// The confirmation's list of private personas couldn't be read, so
/// nothing can be deleted on its word.
pub const LIST_FAILED: &str =
    "The private personas couldn\u{2019}t be read. Check again to read them once more.";

/// What the dialog says once an earlier write to the computer named
/// `computer`, whose answer was lost, is settled: the person's own save
/// can go now, with a fresh press.
pub fn earlier_settled(computer: Option<&str>) -> String {
    format!(
        "The earlier change to the private personas on {} is settled. Close this and try \
         again.",
        computer_words(computer)
    )
}

/// The review's title for a new version of `title`.
pub fn review_title(title: &str) -> String {
    format!("Save a new version of {title}?")
}

/// The title over what still uses `title` when its deletion was refused.
pub fn in_use_title(title: &str) -> String {
    format!("{title} is in use")
}

/// The computer as a sentence names it: its name, or "this computer".
fn computer_words(computer: Option<&str>) -> &str {
    named(computer).unwrap_or("this computer")
}

// --- What changed in the instructions --------------------------------------------

/// The sentences a new version adds to the instructions and the ones it
/// takes out, each in the order the instructions have them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstructionChanges {
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// The sentences of `text`: each line split after a full stop, question or
/// exclamation mark followed by a space, trimmed, empty ones left out. The
/// instructions are template text and are compared as written.
fn sentences(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in text.lines() {
        let mut start = 0;
        let bytes = line.as_bytes();
        for (at, byte) in bytes.iter().enumerate() {
            let ends = matches!(byte, b'.' | b'?' | b'!') && bytes.get(at + 1) == Some(&b' ');
            if ends {
                found.push(line[start..=at].trim().to_owned());
                start = at + 1;
            }
        }
        found.push(line[start..].trim().to_owned());
    }
    found.retain(|sentence| !sentence.is_empty());
    found
}

/// What `after` adds to and takes from the instructions `before`, sentence
/// by sentence: the sentences outside the longest run the two share in
/// order.
pub fn instruction_changes(before: &str, after: &str) -> InstructionChanges {
    let (old, new) = (sentences(before), sentences(after));
    // The longest common subsequence, by the usual table.
    let mut table = vec![vec![0usize; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            table[i][j] = if old[i] == new[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let mut changes = InstructionChanges::default();
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            i += 1;
            j += 1;
        } else if j < new.len() && (i == old.len() || table[i][j + 1] >= table[i + 1][j]) {
            changes.added.push(new[j].clone());
            j += 1;
        } else {
            changes.removed.push(old[i].clone());
            i += 1;
        }
    }
    changes
}

/// Sentences as a section quotes them: each in quotation marks, the first
/// few only, and how many more there are.
pub fn quoted(sentences: &[String]) -> String {
    let shown: Vec<String> = sentences
        .iter()
        .take(QUOTED_MOST)
        .map(|sentence| format!("\u{201c}{sentence}\u{201d}"))
        .collect();
    let more = sentences.len().saturating_sub(QUOTED_MOST);
    match more {
        0 => shown.join(" "),
        1 => format!("{} and 1 more sentence", shown.join(" ")),
        more => format!("{} and {more} more sentences", shown.join(" ")),
    }
}

// --- What changed in the tools ------------------------------------------------------

/// The service's name for tool group `tag`, or the tag when it names none.
fn tool_name<'a>(tag: &'a str, names: &'a [Served]) -> &'a str {
    names
        .iter()
        .find(|served| served.id == tag)
        .map_or(tag, |served| served.title.as_str())
}

/// One entry of a list as a new version declares it.
struct Declared {
    id: String,
    need: Need,
    /// None for a flow, which names no delivery.
    delivery: Option<Delivery>,
}

fn tools(list: &[Capability]) -> Vec<Declared> {
    list.iter()
        .map(|entry| Declared {
            id: entry.capability().to_owned(),
            need: entry.want().need(),
            delivery: Some(entry.shown_delivery()),
        })
        .collect()
}

fn skills(list: &[Skill]) -> Vec<Declared> {
    list.iter()
        .map(|entry| Declared {
            id: entry.name().to_owned(),
            need: entry.want().need(),
            delivery: Some(widen(entry.shown_delivery())),
        })
        .collect()
}

fn flows(list: &[Flow]) -> Vec<Declared> {
    list.iter()
        .map(|entry| Declared {
            id: entry.flow.as_str().to_owned(),
            need: entry.need,
            delivery: None,
        })
        .collect()
}

/// What a new version changes in the tool groups, in one line: "Added Ask
/// questions as optional. No tools were removed." `names` are the
/// service's names for the tool groups. None when they are the same.
pub fn tools_changed(
    before: &[Capability],
    after: &[Capability],
    names: &[Served],
) -> Option<String> {
    list_changed(&tools(before), &tools(after), names, "tools")
}

/// What changes from `before` to `after` in a list of `things`, in one line.
/// An entry that keeps its requirement but reaches the Fonso another way is
/// said by where it is found now.
fn list_changed(
    before: &[Declared],
    after: &[Declared],
    names: &[Served],
    things: &str,
) -> Option<String> {
    let find = |list: &[Declared], id: &str| list.iter().position(|entry| entry.id == id);
    let mut added = Vec::new();
    let mut changed = Vec::new();
    let mut moved = Vec::new();
    for entry in after {
        let name = tool_name(&entry.id, names);
        let need = need_words(entry.need).to_lowercase();
        match find(before, &entry.id).map(|at| &before[at]) {
            None => added.push(format!("{name} as {need}")),
            Some(was) if was.need != entry.need => changed.push(format!("{name} {need}")),
            Some(was) if was.delivery != entry.delivery => {
                let delivery = entry.delivery.map_or("", delivery_words);
                moved.push(format!("{name} to {delivery}"));
            }
            Some(_) => {}
        }
    }
    let removed: Vec<String> = before
        .iter()
        .filter(|entry| find(after, &entry.id).is_none())
        .map(|entry| tool_name(&entry.id, names).to_owned())
        .collect();
    if added.is_empty() && changed.is_empty() && moved.is_empty() && removed.is_empty() {
        return None;
    }
    let mut said = Vec::new();
    if !added.is_empty() {
        said.push(format!("Added {}.", and_list(&added)));
    }
    if !changed.is_empty() {
        said.push(format!("Made {}.", and_list(&changed)));
    }
    if !moved.is_empty() {
        said.push(format!("Moved {}.", and_list(&moved)));
    }
    if removed.is_empty() {
        said.push(format!("No {things} were removed."));
    } else {
        said.push(format!("Removed {}.", and_list(&removed)));
        if added.is_empty() {
            said.push(format!("No {things} were added."));
        }
    }
    Some(said.join(" "))
}

/// What a new version changes in the persona's options, in one line.
fn options_changed(before: &[OptionDef], after: &[OptionDef]) -> Option<String> {
    let titles = |list: Vec<&OptionDef>| -> Vec<String> {
        list.into_iter()
            .map(|option| option.title.clone())
            .collect()
    };
    let twin = |list: &[OptionDef], id: &str| list.iter().find(|one| one.id == id).cloned();
    let added = titles(
        after
            .iter()
            .filter(|one| twin(before, &one.id).is_none())
            .collect(),
    );
    let changed = titles(
        after
            .iter()
            .filter(|one| twin(before, &one.id).is_some_and(|was| was != **one))
            .collect(),
    );
    let removed = titles(
        before
            .iter()
            .filter(|one| twin(after, &one.id).is_none())
            .collect(),
    );
    let said: Vec<String> = [("Added", added), ("Changed", changed), ("Removed", removed)]
        .into_iter()
        .filter(|(_, titles)| !titles.is_empty())
        .map(|(verb, titles)| format!("{verb} {}.", and_list(&titles)))
        .collect();
    (!said.is_empty()).then(|| said.join(" "))
}

// --- Who the new version reaches ----------------------------------------------------

/// What the review says of who a new version of `title` reaches, when the
/// version it replaces is `version` and the service says `used_by` uses
/// the persona. The Fonsos on that version take the new one with their
/// next plan; a quick-session slot on it starts new sessions with it.
/// Users of other versions keep the version they have.
pub fn who_changes(used_by: Option<&UsedBy>, version: u64, title: &str) -> String {
    let Some(used_by) = used_by else {
        return format!("Which Fonsos use {title} isn\u{2019}t known.");
    };
    let fonsos: Vec<String> = used_by
        .agents()
        .iter()
        .filter(|agent| agent.version() == version)
        .map(|agent| {
            agent
                .name()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(agent.agent_id())
                .to_owned()
        })
        .collect();
    let slots = used_by.slots().iter().any(|slot| slot.version() == version);
    let mut said = Vec::new();
    if !fonsos.is_empty() {
        said.push(format!(
            "{} will use this version with the next plan.",
            and_list(&fonsos)
        ));
    }
    if slots {
        said.push(format!(
            "New sessions that use {title} will start with it. Open sessions keep their version."
        ));
    }
    if said.is_empty() {
        return format!("No Fonso or quick session uses this version of {title}.");
    }
    said.join(" ")
}

/// A saved edit reaches only the Fonsos that used the version it replaced.
pub fn saved_edit(used_by: Option<&UsedBy>, replaces: u64) -> String {
    let Some(used_by) = used_by else {
        return "Saved.".into();
    };
    let mut users = used_by
        .agents()
        .iter()
        .filter(|agent| agent.version() == replaces);
    let first = users.next();
    let others = users.count();
    match (first, others) {
        (None, _) => "Saved.".into(),
        (Some(agent), 0) => match agent.name().map(str::trim).filter(|name| !name.is_empty()) {
            Some(name) => format!("Saved. {name} uses it from its next refresh."),
            None => "Saved. One Fonso uses it from its next refresh.".into(),
        },
        (Some(agent), others) => {
            match agent.name().map(str::trim).filter(|name| !name.is_empty()) {
                Some(name) if others == 1 => {
                    format!("Saved. {name} and 1 other use it from their next refresh.")
                }
                Some(name) => {
                    format!("Saved. {name} and {others} others use it from their next refresh.")
                }
                None => format!(
                    "Saved. {} Fonsos use it from their next refresh.",
                    others + 1
                ),
            }
        }
    }
}

// --- The review of a new version ---------------------------------------------------

/// One part of the review: what it is about and what changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub heading: &'static str,
    pub words: String,
}

/// The review of saving `after` as a new version of the kept version
/// `before`: everything that changed, and who the new version reaches.
/// `names` are the service's names for the tool groups, skills and flows;
/// `used_by` is who the service says uses the persona, `replaces` the number
/// of the persona's latest version, which the new one replaces for them (the
/// service can have made it by itself after `before`), and `base_title` the
/// Catalog title of the persona it builds on, when the caller has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub sections: Vec<Section>,
    pub who: String,
}

pub fn review(
    before: &LoadedBase,
    after: &EditDraft,
    names: &ServedLists,
    used_by: Option<&UsedBy>,
    replaces: u64,
    base_title: Option<&str>,
) -> Review {
    let mut sections = Vec::new();
    let said = [
        (TITLE_CHANGED, before.title(), &after.title),
        (SUMMARY_CHANGED, before.summary(), &after.summary),
    ];
    sections.extend(said.into_iter().filter(|(_, was, now)| was != now).map(
        |(heading, _, now)| Section {
            heading,
            words: now.clone(),
        },
    ));
    if let (Some(version), Some(Base::Catalog(base))) = (&after.base_version, &after.extends)
        && before.requires().packages.0.get(base) != Some(version)
    {
        sections.push(Section {
            heading: BUILDS_ON,
            words: base_at(base, base_title, version),
        });
    }
    let instructions = instruction_changes(before.prompt(), &after.prompt);
    if !instructions.added.is_empty() {
        sections.push(Section {
            heading: ADDED_TO_INSTRUCTIONS,
            words: quoted(&instructions.added),
        });
    }
    if !instructions.removed.is_empty() {
        sections.push(Section {
            heading: REMOVED_FROM_INSTRUCTIONS,
            words: quoted(&instructions.removed),
        });
    }
    let body = before.body();
    let lists = [
        (
            TOOLS_CHANGED,
            tools_changed(&body.capabilities, &after.capabilities, &names.capabilities),
        ),
        (
            SKILLS_CHANGED,
            list_changed(
                &skills(&body.skills),
                &skills(&after.skills),
                &names.skills,
                "skills",
            ),
        ),
        (
            FLOWS_CHANGED,
            list_changed(
                &flows(&body.flows),
                &flows(&after.flows),
                &names.flows,
                "flows",
            ),
        ),
        (
            OPTIONS_CHANGED,
            options_changed(&body.options, &after.options),
        ),
    ];
    sections.extend(lists.into_iter().filter_map(|(heading, words)| {
        Some(Section {
            heading,
            words: words?,
        })
    }));
    Review {
        sections,
        who: who_changes(used_by, replaces, before.title()),
    }
}

// --- Deleting a private copy -------------------------------------------------------

/// The Catalog shows the latest version only. The list is ordered by
/// digest, not by version, and intermediate versions can be deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deletion {
    version: u64,
    previous: Option<(u64, bool)>,
}

impl Deletion {
    pub fn reviewed(list: &PersonaList, slot: &SlotReference) -> Option<Self> {
        if !list.is_complete() {
            return None;
        }
        let current = list
            .rows()
            .iter()
            .find(|row| row.slot() == slot && row.is_latest())?;
        let lineage = current.lineage()?;
        let mut previous = None;
        for row in list.rows() {
            if row.slot().slug != slot.slug || row.slot() == slot {
                continue;
            }
            if row.lineage()? != lineage || row.is_latest() || row.version() >= current.version() {
                return None;
            }
            // A missing dependency prevents selection, not succession.
            previous = previous.max(Some((row.version(), row.is_selectable())));
        }
        Some(Self {
            version: current.version(),
            previous,
        })
    }

    pub fn title(&self, title: &str) -> String {
        format!("Delete version {} of {title}?", self.version)
    }

    pub fn note(&self, computer: Option<&str>, original: Option<&str>) -> String {
        let from = computer_words(computer);
        let effect = match self.previous {
            Some((v, true)) => format!("Version {v} will become current again."),
            Some((v, false)) => format!(
                "Version {v} will become current again, but it can’t be selected on {from} right now."
            ),
            None => format!("This is the last private version on {from}."),
        };
        match named(original) {
            Some(name) => format!(
                "{effect} The original persona ({name}) and published versions in Catalog won’t change."
            ),
            None => format!("{effect} Published versions in Catalog won’t change."),
        }
    }
}

/// What a deletion refused because the copy is in use shows: who still
/// uses it, and what to change first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InUse {
    pub headline: String,
    pub advice: String,
}

/// The names of the Fonsos `agents` (their ids, as a refusal names them),
/// as `used_by` names them: none for a Fonso it doesn't name. The id never
/// stands in for a name here.
pub fn fonso_names(agents: &[String], used_by: Option<&UsedBy>) -> Vec<Option<String>> {
    agents
        .iter()
        .map(|id| {
            used_by
                .and_then(|used_by| used_by.agents().iter().find(|agent| agent.agent_id() == id))
                .and_then(|agent| agent.name())
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        })
        .collect()
}

/// What the refusal of deleting `title` says still uses it: the Fonsos by
/// name (`fonsos`, none for one without a name) and how many quick-session
/// slots. "Mira and a quick-session slot still use Reviewer."
pub fn in_use(fonsos: &[Option<String>], slots: usize, title: &str) -> InUse {
    let named: Vec<String> = fonsos.iter().flatten().cloned().collect();
    let unnamed = fonsos.len() - named.len();
    let mut users = named.clone();
    match unnamed {
        0 => {}
        1 if named.is_empty() => users.push("a Fonso".into()),
        1 => users.push("another Fonso".into()),
        more if named.is_empty() => users.push(format!("{more} Fonsos")),
        more => users.push(format!("{more} other Fonsos")),
    }
    match slots {
        0 => {}
        1 => users.push("a quick-session slot".into()),
        more => users.push(format!("{more} quick-session slots")),
    }
    let headline = if users.is_empty() {
        format!("Something still uses {title}.")
    } else {
        let who = and_list(&users);
        let one = users.len() == 1 && unnamed + slots <= 1;
        let verb = if one { "uses" } else { "use" };
        format!("{} still {verb} {title}.", capitalized(&who))
    };
    let mut steps = Vec::new();
    match (named.as_slice(), unnamed) {
        ([], 0) => {}
        ([one], 0) => steps.push(format!("Change {one}\u{2019}s persona")),
        (many, 0) => {
            let owners: Vec<String> = many.iter().map(|name| format!("{name}\u{2019}s")).collect();
            steps.push(format!("Change {} personas", and_list(&owners)));
        }
        _ => steps.push("Change the persona of each Fonso that uses it".into()),
    }
    if slots > 0 {
        steps.push(format!("replace {title} in the session list"));
    }
    let advice = if steps.is_empty() {
        "Stop using this private copy before deleting it.".into()
    } else {
        format!("{} before deleting this private copy.", steps.join(" and "))
    };
    InUse { headline, advice }
}

// --- The input gate ------------------------------------------------------------------

/// The operation the press that sends `write` to `computer` authorises at
/// the input gate: the write's own call, on the persona it changes (by
/// name for a new one, by name and digest for a new version, by digest for
/// a deletion), and which kind of save it is.
pub fn operation(computer: &ComputerId, write: &Write) -> Operation {
    let (target, choice) = match write {
        Write::Create(create) => (create.draft().slug.as_str().to_owned(), "create"),
        Write::Fork(fork) => (fork.slug().as_str().to_owned(), "copy"),
        Write::Edit(edit) => (edit.base_slot().to_string(), "new version"),
        Write::Delete(delete) => (delete.digest().as_str().to_owned(), "delete"),
    };
    Operation {
        kind: write.op().name(),
        target: format!("{}:{target}", computer.as_str()),
        choice: choice.into(),
    }
}

// --- Where a pressed write stands ----------------------------------------------------

/// What the person pressed to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// A new persona, from New persona….
    Create,
    /// A copy, from Save copy.
    Copy,
    /// A new version, from the review's Save new version.
    NewVersion,
    /// The deletion of one kept version.
    Delete,
}

impl Asked {
    /// What a press of `write` asked for.
    pub fn of(write: &Write) -> Asked {
        match write {
            Write::Create(_) => Asked::Create,
            Write::Fork(_) => Asked::Copy,
            Write::Edit(_) => Asked::NewVersion,
            Write::Delete(_) => Asked::Delete,
        }
    }

    /// The title of the dialog that shows a pressed write of `title`.
    pub fn title(self, title: &str) -> String {
        match self {
            Asked::Create => format!("Create {title}"),
            Asked::Copy => format!("Save {title} as a copy"),
            Asked::NewVersion => review_title(title),
            Asked::Delete => super::delete_title(title),
        }
    }

    /// The past participle a sentence about the outcome takes.
    fn done(self) -> &'static str {
        match self {
            Asked::Create => "created",
            Asked::Copy | Asked::NewVersion => "saved",
            Asked::Delete => "deleted",
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Asked::Delete => "deletion",
            Asked::Create | Asked::Copy | Asked::NewVersion => "save",
        }
    }
}

/// Where a write the person pressed stands, from the moment it went out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// It went out under the ticket, and its answer hasn't come.
    Sent(WriteTicket),
    /// The original write's receipt lookup is out and may be shared across steps.
    Checking(CheckTicket),
    /// Its answer was lost and no read could tell what became of it. Only
    /// the person's Check again reads again.
    Unknown(WriteTicket),
    /// The service confirmed it, in its answer or in a receipt lookup.
    Made,
    /// Its answer was lost, and a later lookup found that it never arrived.
    NotMade,
    /// It proved never to have left the app.
    NotSent,
    /// The service refused it.
    Refused(Refusal),
}

impl Stage {
    /// The stage after the answer to `ticket` came as `answered`, when the
    /// write is the one sent under that ticket; otherwise `None`, and
    /// nothing changes. An unresolved write goes to [`Stage::Unknown`]
    /// until its check read is asked ([`Stage::checking`]).
    pub fn answered(&self, ticket: &WriteTicket, answered: Answered) -> Option<Stage> {
        if *self != Stage::Sent(ticket.clone()) {
            return None;
        }
        Some(match answered {
            Answered::Confirmed(_) => Stage::Made,
            Answered::Refused(refusal) => Stage::Refused(refusal),
            Answered::NotSent => Stage::NotSent,
            Answered::Unresolved => Stage::Unknown(ticket.clone()),
            Answered::Stale => return None,
        })
    }

    /// Waits for the receipt lookup `ticket` of this write, also in place of
    /// an earlier one that a new connection left without an answer.
    pub fn checking(&self, ticket: CheckTicket) -> Option<Stage> {
        let write = match self {
            Stage::Checking(held) if *held != ticket => Some(held.write()),
            _ => self.unconfirmed_write(),
        };
        (write == Some(ticket.write())).then_some(Stage::Checking(ticket))
    }

    /// The stage after the check read `ticket` said `checked`, when it is
    /// the read this stage waits for; otherwise `None`.
    pub fn checked(&self, ticket: &CheckTicket, checked: Checked) -> Option<Stage> {
        if *self != Stage::Checking(ticket.clone()) {
            return None;
        }
        Some(match checked {
            Checked::Made => Stage::Made,
            Checked::NotMade => Stage::NotMade,
            Checked::Unknown => Stage::Unknown(ticket.write().clone()),
            Checked::Stale => return None,
        })
    }

    /// Whether Check again is offered: only once a read couldn't tell.
    pub fn may_check_again(&self) -> bool {
        self.unconfirmed_write().is_some()
    }

    /// Which write Check again can check, even if another window has moved on.
    pub fn unconfirmed_write(&self) -> Option<&WriteTicket> {
        match self {
            Stage::Unknown(ticket) => Some(ticket),
            _ => None,
        }
    }

    /// Whether the stage waits for an answer, so the dialog shows no button
    /// that acts.
    pub fn waiting(&self) -> bool {
        matches!(self, Stage::Sent(_) | Stage::Checking(_))
    }

    /// What the dialog says of the write of `title`, kept on `computer`, at
    /// this stage. Nothing once it was made: the dialog closes.
    pub fn words(&self, asked: Asked, title: &str, computer: Option<&str>) -> Option<String> {
        let at = computer_words(computer);
        let done = asked.done();
        Some(match self {
            Stage::Sent(_) => match asked {
                Asked::Delete => format!("Deleting {title}\u{2026}"),
                Asked::Create => format!("Creating {title}\u{2026}"),
                Asked::Copy | Asked::NewVersion => format!("Saving {title}\u{2026}"),
            },
            Stage::Checking(_) => format!(
                "The answer from {at} was lost. Checking whether {title} was {done}\u{2026}"
            ),
            Stage::Unknown(_) => format!(
                "It isn\u{2019}t known whether {title} was {done}: the answer from {at} was \
                 lost. Check again reads it from {at}; nothing is sent again."
            ),
            Stage::Made => return None,
            Stage::NotMade => match asked {
                Asked::NewVersion => {
                    "The changes didn\u{2019}t arrive, so nothing was saved. You can save them again."
                }
                Asked::Create | Asked::Copy => {
                    "The persona didn\u{2019}t arrive, so nothing was created. You can try again."
                }
                Asked::Delete => {
                    "The request didn\u{2019}t arrive, so nothing was deleted. You can try again."
                }
            }
            .into(),
            Stage::NotSent => format!(
                "The {} didn\u{2019}t reach {at}. Nothing changed.",
                asked.noun()
            ),
            Stage::Refused(refusal) => refused(refusal, asked, title, computer),
        })
    }
}

/// What the refusal of a write of `title` says, in plain words. A deletion
/// refused because the copy is in use shows who uses it instead
/// ([`in_use`]); this is the line for when it can't.
pub fn refused(refusal: &Refusal, asked: Asked, title: &str, computer: Option<&str>) -> String {
    let at = computer_words(computer);
    match refusal {
        Refusal::InvalidField { field } if matches!(field.as_str(), "slug" | "title") => {
            "That name can’t be used.".into()
        }
        Refusal::InvalidField { .. } | Refusal::InvalidUnclassified { .. } => {
            format!("Part of {title} can\u{2019}t be {} as it is.", asked.done())
        }
        Refusal::NameTaken { .. } => super::names::DUPLICATE.into(),
        Refusal::EditStale { .. } | Refusal::VersionExists { .. } => format!(
            "{title} changed since it was opened. Close the editor and open its newest version."
        ),
        Refusal::DependencyMissing { package, .. } => {
            format!("{package} isn\u{2019}t installed on {at}.")
        }
        Refusal::BaseUnsupported { package } => {
            format!("A private persona can\u{2019}t build on {package}.")
        }
        Refusal::ChainTooDeep { .. } => format!("{title} builds on too many other personas."),
        Refusal::PrivateMissing { .. } => format!("{title} is no longer kept on {at}."),
        Refusal::InUse { .. } => format!("Something still uses {title}."),
        Refusal::InMove { .. } => format!(
            "A Fonso that uses {title} is moving to another computer. Try again once it has moved."
        ),
        Refusal::SlotIneligible { .. } => {
            format!("A quick-session slot that uses {title} couldn\u{2019}t use this version.")
        }
        Refusal::OptionChanged { option } => {
            format!("The option \u{201c}{option}\u{201d} differs from the one {title} builds on.")
        }
        Refusal::TemplateInvalid { errors } => match errors.iter().find_map(|error| error.line) {
            Some(line) => format!("The instructions have a problem on line {line}."),
            None => "The instructions have a problem.".into(),
        },
        Refusal::MessageToolOption => KEEPS_TOOLS.into(),
        Refusal::RequestKeyConflict
        | Refusal::CallerNotAdmitted
        | Refusal::AgentNotHead
        | Refusal::Malformed { .. }
        | Refusal::Other { .. } => format!("The {} was refused by {at}.", asked.noun()),
    }
}

/// A refusal the person can resolve at a field, rather than in a separate dialog.
pub fn refusal_field(refusal: &Refusal) -> Option<(super::Tab, &'static str)> {
    use super::Tab;
    Some(match refusal {
        Refusal::NameTaken { .. } => (Tab::Persona, "title"),
        Refusal::InvalidField { field } => match field
            .strip_prefix("body.")
            .unwrap_or(field)
            .split(['.', '['])
            .next()?
        {
            "slug" | "title" => (Tab::Persona, "title"),
            "summary" => (Tab::Persona, "summary"),
            "extends" => (Tab::Advanced, "extends"),
            "prompt" => (Tab::Advanced, "prompt"),
            "options" => (Tab::Advanced, "options"),
            "capabilities" => (Tab::Tools, "capabilities"),
            "skills" => (Tab::Skills, "skills"),
            "flows" => (Tab::Flows, "flows"),
            _ => return None,
        },
        Refusal::BaseUnsupported { .. } | Refusal::ChainTooDeep { .. } => {
            (Tab::Advanced, "extends")
        }
        Refusal::TemplateInvalid { .. } => (Tab::Advanced, "prompt"),
        Refusal::OptionChanged { .. } | Refusal::MessageToolOption => (Tab::Advanced, "options"),
        _ => return None,
    })
}

/// Why nothing was sent for a write of `title`, in plain words: what the
/// editor holds can't back it, or the computer is busy with another write.
pub fn not_sent(reason: &NotReserved, title: &str, computer: Option<&str>) -> String {
    let at = computer_words(computer);
    match reason {
        NotReserved::NotEligible(
            NotEligible::NothingSelected | NotEligible::NoList | NotEligible::NotRead,
        ) => format!("{title} is still being read from {at}."),
        NotReserved::NotEligible(NotEligible::NotSelectable) => {
            format!("{title} is no longer kept on {at}.")
        }
        NotReserved::NotEligible(NotEligible::NotLatest | NotEligible::OtherVersion) => format!(
            "{title} changed since it was opened. Close the editor and open its newest version."
        ),
        NotReserved::NotEligible(NotEligible::Blocked(_)) => format!(
            "A persona {title} needs isn\u{2019}t installed on {at} at the version it uses."
        ),
        NotReserved::NotEligible(NotEligible::Options(OptionsBlocked::MessageTool { .. })) => {
            KEEPS_TOOLS.into()
        }
        NotReserved::NotEligible(NotEligible::Options(_)) => {
            format!("Part of {title} can\u{2019}t be saved as it is.")
        }
        NotReserved::Busy => {
            format!("Another change to the private personas on {at} hasn\u{2019}t finished yet.")
        }
        NotReserved::KeySpent | NotReserved::Retired | NotReserved::Changed => {
            "The persona changed after this review. Close it and review again.".into()
        }
    }
}

/// The earlier write may belong to a different editor. Its hidden identifier
/// does not stand in for the display name.
pub fn written(write: &Write) -> String {
    match write {
        Write::Create(create) => create.draft().title.clone(),
        Write::Fork(_) | Write::Edit(_) | Write::Delete(_) => "a private persona".to_owned(),
    }
}

/// The confirmation's subject line, and the review's: "Reviewer · Private
/// on Studio".
pub fn subject(title: &str, computer: Option<&str>) -> String {
    super::kept_on(title, computer)
}
