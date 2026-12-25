//! The persona an editor opening drafts, as its Overview tab shows and
//! changes it: the title, the name, the summary and what it builds on, by
//! rules that hold without a window.
//!
//! What may change depends on how the editor opened ([`Start`]):
//!
//! - A new persona sets all four. It builds on nothing or on Fonso base
//!   (the Catalog persona `@cortexkit/persona-base`), and starts on nothing.
//! - A copy starts as its source. Its title and name can change at once, its
//!   summary and base once the source was read. Until then those two show as
//!   far as the app knows them.
//! - An edit keeps its name and its base, though it may take a newer version
//!   of that base when the service says one waits. Its title and summary come from
//!   the read of the version it edits; until that read is held nothing is
//!   shown and nothing can change.
//!
//! The draft counts its own changes (its revision), so a control drawn
//! for one revision can tell whether the draft moved on since.

use super::{FONSO_BASE, FONSO_BASE_PACKAGE, NONE, Start, UNKNOWN};
use crate::wire::persona_authoring::private::{BaseUpdate, Content, ForkedFrom, LoadedBase};
use crate::wire::persona_authoring::{Base, ExactVersion, PackageName, Slug};

// --- Words ----------------------------------------------------------------------

pub const TITLE: &str = "Title";
pub const NAME: &str = "Name";
pub const SUMMARY: &str = "Summary";
pub const BUILDS_ON: &str = "Builds on";
/// What a persona with no base serves, under Builds on.
pub const FOR_HIRING_AND_QUICK_SESSIONS: &str = "Available for hiring and quick sessions.";
/// What a persona on Fonso base serves, under Builds on.
pub const FOR_HIRING_ONLY: &str =
    "For hiring only. Quick sessions cannot use personas built on Fonso base.";
/// The note at the foot of a new persona that builds on nothing.
pub const START_WITH_INSTRUCTIONS: &str =
    "Start with Instructions. Add tools only if this persona needs them.";
/// The note at the foot of a new persona on Fonso base.
pub const INHERITED_ALONGSIDE: &str =
    "Inherited instructions and tools appear alongside your additions.";
/// Between a base's name and its package, and a release's package and
/// version, as the Overview writes them.
const BETWEEN: &str = "  \u{b7}  ";

/// The note under a copy's source: the copy keeps its own text whatever the
/// original does later.
pub fn independent_copy(original: &str) -> String {
    format!("This is an independent copy. Updates to {original} will not change it.")
}

// --- The fields -----------------------------------------------------------------

/// One field of the Overview.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Title,
    Name,
    Summary,
    BuildsOn,
}

impl Field {
    pub const ALL: [Field; 4] = [Field::Title, Field::Name, Field::Summary, Field::BuildsOn];

    pub fn words(self) -> &'static str {
        match self {
            Field::Title => TITLE,
            Field::Name => NAME,
            Field::Summary => SUMMARY,
            Field::BuildsOn => BUILDS_ON,
        }
    }
}

/// Fonso base as a new persona builds on it: the Catalog persona, named
/// without a version (the service settles the installed one on save).
pub fn alfonso_base() -> Base {
    Base::Catalog(PackageName::parse(FONSO_BASE_PACKAGE).expect("a package name"))
}

/// What a new persona may build on, in the order the picker offers them.
pub fn base_choices() -> [Option<Base>; 2] {
    [None, Some(alfonso_base())]
}

/// What a persona builds on, as the Overview writes it: "None", "Alfonso
/// base  ·  @cortexkit/persona-base", or the base's package name; a dash
/// when it isn't known.
pub fn builds_on_words(builds_on: Option<Option<&Base>>) -> String {
    match builds_on {
        None => UNKNOWN.into(),
        Some(None) => NONE.into(),
        Some(Some(Base::Builtin)) => FONSO_BASE.into(),
        Some(Some(Base::Catalog(name))) if name.as_str() == FONSO_BASE_PACKAGE => {
            format!("{FONSO_BASE}{BETWEEN}{FONSO_BASE_PACKAGE}")
        }
        Some(Some(Base::Catalog(name))) => name.as_str().into(),
    }
}

/// The sentence under Builds on saying where the persona can be used, when
/// that is known: no base serves hiring and quick sessions, Fonso base
/// serves hiring only. Any other base, or none known, says nothing: a base
/// of a base could still be Fonso base.
pub fn availability(builds_on: Option<Option<&Base>>) -> Option<&'static str> {
    match builds_on {
        Some(None) => Some(FOR_HIRING_AND_QUICK_SESSIONS),
        Some(Some(Base::Catalog(name))) if name.as_str() == FONSO_BASE_PACKAGE => {
            Some(FOR_HIRING_ONLY)
        }
        _ => None,
    }
}

// --- A copy's source ------------------------------------------------------------

/// What the app already holds of a copy's source when the editor opens: its
/// summary and base, each `None` when it doesn't know them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceFacts {
    pub summary: Option<String>,
    pub builds_on: Option<Option<Base>>,
}

/// Where a copy comes from, as its Overview names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Copied {
    /// An installed Catalog release, by its package, version and title.
    Catalog { release: ForkedFrom, title: String },
    /// A private persona of the same computer, by its title.
    Private { title: String },
}

impl Copied {
    /// The line beside Copied from: "@cortexkit/persona-code  ·  2.0.0", or a
    /// private persona's title.
    pub fn words(&self) -> String {
        match self {
            Copied::Catalog { release, .. } => format!(
                "{}{BETWEEN}{}",
                release.name.as_str(),
                release.version.as_str()
            ),
            Copied::Private { title } => title.clone(),
        }
    }

    /// The note under it, naming the original by its title.
    pub fn note(&self) -> String {
        match self {
            Copied::Catalog { title, .. } | Copied::Private { title } => independent_copy(title),
        }
    }
}

// --- The draft --------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    New,
    Copy(Copied),
    Edit,
}

/// An opening's Overview as the person has it now. A value is `None` when
/// it isn't known; a known empty one is `Some("")`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    kind: Kind,
    title: Option<String>,
    /// The name as typed: the slug `persona.save` takes.
    name: Option<String>,
    summary: Option<String>,
    builds_on: Option<Option<Base>>,
    /// Whether what it starts from was read: the version an edit edits, or
    /// a copy's source. A new persona starts from nothing.
    read: bool,
    /// The title the source has, which a copy keeps unless the person types
    /// another.
    source_title: Option<String>,
    /// The base the source has, once it was read.
    source_base: Option<Option<Base>>,
    /// The version of its Catalog base the version an edit edits was saved
    /// with, once it was read.
    pinned_base: Option<ExactVersion>,
    /// The newer version of that base the person took instead.
    taken_base: Option<ExactVersion>,
    revision: u64,
}

impl Draft {
    /// The draft an opening on `start` begins with. `source` is what the
    /// app knows of a copy's source; a new persona and an edit ignore it.
    pub fn new(start: &Start, source: SourceFacts) -> Self {
        let (kind, title, name, summary, builds_on) = match start {
            Start::New => (
                Kind::New,
                Some(String::new()),
                Some(String::new()),
                Some(String::new()),
                Some(None),
            ),
            Start::ForkCatalog { release, title } => (
                Kind::Copy(Copied::Catalog {
                    release: release.clone(),
                    title: title.clone(),
                }),
                Some(title.clone()),
                Some(String::new()),
                source.summary,
                source.builds_on,
            ),
            Start::ForkPrivate { title, .. } => (
                Kind::Copy(Copied::Private {
                    title: title.clone(),
                }),
                Some(title.clone()),
                Some(String::new()),
                source.summary,
                source.builds_on,
            ),
            Start::Edit { .. } => (Kind::Edit, None, None, None, None),
        };
        Self {
            source_title: matches!(kind, Kind::Copy(_))
                .then(|| title.clone())
                .flatten(),
            source_base: None,
            read: kind == Kind::New,
            kind,
            title,
            name,
            summary,
            builds_on,
            pinned_base: None,
            taken_base: None,
            revision: 0,
        }
    }

    /// The count of changes made to the draft since it opened.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Takes an edit's Overview from the version `persona.read` gave: its
    /// title, name, summary and base. Only an edit whose Overview isn't
    /// known yet takes it, so nothing the person sees changes under them;
    /// returns whether it did. The draft revision doesn't move: nothing was
    /// changed by the person.
    pub fn load(&mut self, base: &LoadedBase) -> bool {
        if self.kind != Kind::Edit || self.read {
            return false;
        }
        self.title = Some(base.title().to_owned());
        self.name = Some(base.slug().as_str().to_owned());
        self.summary = Some(base.summary().to_owned());
        self.builds_on = Some(base.body().extends.clone());
        self.pinned_base = match &base.body().extends {
            Some(Base::Catalog(name)) => base.requires().packages.0.get(name).cloned(),
            Some(Base::Builtin) | None => None,
        };
        self.read = true;
        true
    }

    /// The version of its Catalog base an edit builds on now. None when it
    /// isn't known, and for a new persona or a copy, which name no version.
    pub fn base_version(&self) -> Option<&ExactVersion> {
        self.taken_base.as_ref().or(self.pinned_base.as_ref())
    }

    /// The newer version of its base the person took, which the save names.
    pub fn taken_base(&self) -> Option<&ExactVersion> {
        self.taken_base.as_ref()
    }

    /// Whether `update` is one this edit can still take: of the base it
    /// builds on, at another version than the draft has.
    pub fn may_take(&self, update: &BaseUpdate) -> bool {
        let same_base = matches!(
            &self.builds_on,
            Some(Some(Base::Catalog(name))) if *name == update.package
        );
        self.kind == Kind::Edit && self.read && same_base && self.base_version() != Some(&update.to)
    }

    /// Builds the draft on the version `update` offers, when it can take it.
    /// Returns whether the draft changed.
    pub fn take_base(&mut self, update: &BaseUpdate) -> bool {
        if !self.may_take(update) {
            return false;
        }
        self.taken_base = Some(update.to.clone());
        self.revision += 1;
        true
    }

    /// The version of its base the person can go back to, once they took a
    /// newer one: the version the persona was saved with.
    pub fn left_base(&self) -> Option<&ExactVersion> {
        self.taken_base.as_ref()?;
        self.pinned_base.as_ref()
    }

    /// Puts the draft back on that version. Returns whether the draft changed.
    pub fn keep_base(&mut self) -> bool {
        if self.left_base().is_none() {
            return false;
        }
        self.taken_base = None;
        self.revision += 1;
        true
    }

    /// Takes a copy's Overview from its source as it was read. The title
    /// is taken only while the person hasn't typed another. Only a copy
    /// whose source wasn't read yet takes it; returns whether it did.
    pub fn load_source(&mut self, source: &Content) -> bool {
        if !matches!(self.kind, Kind::Copy(_)) || self.read {
            return false;
        }
        if self.title == self.source_title {
            self.title = Some(source.title().to_owned());
        }
        self.source_title = Some(source.title().to_owned());
        self.summary = Some(source.summary().to_owned());
        self.source_base = Some(source.body().extends.clone());
        self.builds_on.clone_from(&self.source_base);
        self.read = true;
        true
    }

    /// Whether a copy builds on something else than its source does.
    pub fn rebased(&self) -> bool {
        self.source_base.is_some() && self.builds_on != self.source_base
    }

    /// The title typed for a copy, when it differs from its source's.
    /// Without one the copy keeps the source's own.
    pub fn retitled(&self) -> Option<&str> {
        let title = self.title.as_deref().map(str::trim)?;
        (!title.is_empty() && Some(title) != self.source_title.as_deref()).then_some(title)
    }

    /// Whether the person may change `field`.
    pub fn editable(&self, field: Field) -> bool {
        match (&self.kind, field) {
            (Kind::New, _) => true,
            (Kind::Copy(_), Field::Title | Field::Name) => true,
            (Kind::Copy(_), Field::Summary | Field::BuildsOn) => self.read,
            (Kind::Edit, Field::Title | Field::Summary) => self.read,
            (Kind::Edit, Field::Name) => false,
            (Kind::Edit, Field::BuildsOn) => false,
        }
    }

    /// A text field's value: the title, the name or the summary. `None` when it isn't known, and for Builds on, which
    /// isn't text ([`Draft::builds_on`]).
    pub fn text(&self, field: Field) -> Option<&str> {
        match field {
            Field::Title => self.title.as_deref(),
            Field::Name => self.name.as_deref(),
            Field::Summary => self.summary.as_deref(),
            Field::BuildsOn => None,
        }
    }

    /// What the persona builds on: `None` when it isn't known, `Some(None)`
    /// for no base.
    pub fn builds_on(&self) -> Option<Option<&Base>> {
        self.builds_on.as_ref().map(Option::as_ref)
    }

    /// Sets text field `field` to `text` when the person may change it.
    /// Returns whether the draft changed.
    pub fn set_text(&mut self, field: Field, text: &str) -> bool {
        if !self.editable(field) {
            return false;
        }
        let held = match field {
            Field::Title => &mut self.title,
            Field::Name => &mut self.name,
            Field::Summary => &mut self.summary,
            Field::BuildsOn => return false,
        };
        if held.as_deref() == Some(text) {
            return false;
        }
        *held = Some(text.to_owned());
        self.revision += 1;
        true
    }

    /// What the person may pick under Builds on: nothing unless it may
    /// change. A copy may also keep, or go back to, its source's own base.
    pub fn base_choices(&self) -> Vec<Option<Base>> {
        if !self.editable(Field::BuildsOn) {
            return Vec::new();
        }
        let mut choices: Vec<_> = base_choices().into();
        if let Some(own) = &self.source_base
            && !choices.contains(own)
        {
            choices.insert(0, own.clone());
        }
        choices
    }

    /// Builds on `base`, when it may change and `base` is one of the
    /// choices. Returns whether the draft changed.
    pub fn set_builds_on(&mut self, base: Option<Base>) -> bool {
        if !self.base_choices().contains(&base) || self.builds_on.as_ref() == Some(&base) {
            return false;
        }
        self.builds_on = Some(base);
        self.revision += 1;
        true
    }

    /// The name as `persona.save` takes it, when what was typed is one.
    pub fn slug(&self) -> Option<Slug> {
        Slug::parse(self.name.as_deref()?)
    }

    /// Where a copy comes from; nothing for a new persona or an edit.
    pub fn copied(&self) -> Option<&Copied> {
        match &self.kind {
            Kind::Copy(copied) => Some(copied),
            Kind::New | Kind::Edit => None,
        }
    }

    /// The note at the foot of a new persona's Overview, which follows what
    /// it builds on. A copy names its source instead, and an edit has none.
    pub fn note(&self) -> Option<&'static str> {
        if self.kind != Kind::New {
            return None;
        }
        match self.builds_on() {
            Some(None) => Some(START_WITH_INSTRUCTIONS),
            Some(Some(base)) if *base == alfonso_base() => Some(INHERITED_ALONGSIDE),
            _ => None,
        }
    }
}
