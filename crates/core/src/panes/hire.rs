//! Hiring an Alfonso: the form, the steps while Prefrontal makes the hire,
//! and the words for every way it can end. The app draws them
//! (`src/dialog/hire/`) and runs the calls; a head's proposal card is in
//! [`proposal`].
//!
//! Every row of the form starts filled, so one press on Hire hires: the
//! person says what the Alfonso is in charge of, and may change the rest. A
//! workspace head is the exception: the person names it, so its name starts
//! empty. Nothing is made before that press. Prefrontal answers a hire once, at the
//! end, so the steps show only what it reported: none while the hire is on its
//! way, and on its answer the steps it finished, the one that failed and why.

use std::borrow::Cow;

use crate::gate::Operation;
use crate::model::harness_name;
use crate::wire::agent_details::{Failure, PersonaChoice, PersonaChoices, PersonaSource, Request};
use crate::wire::harness_switch::ModelRef;
use crate::wire::head_model::{Choices, Selection};
pub use crate::wire::hire::HARNESSES;
use crate::wire::hire::{self as wire, Hire, Hired, PURPOSE_MAX, Placement, Step};
use crate::wire::import_run::NewAvatar;
use crate::wire::model_names::Names;

use super::details_dialog::Reading;
use super::details_dialog::harness::{Label, Offered, label, model_words, offered};
use super::model_dialog::{chosen_model_words, unchosen_effort};
use super::paid_fold;
use super::private_personas::{self, Follow, Versions};

pub mod computers;
pub mod follow;
mod persona;
pub mod picks;
pub mod proposal;
pub mod restart;
pub mod start;

pub use persona::{COMPOSED_NOT_YET, MadeOf, PROPOSED_CATALOG, PersonaAt, Preview, SEE};
pub use start::{Folders, STARTS_IN, StartsIn};

#[cfg(test)]
mod tests;

#[cfg(test)]
mod follow_tests;

#[cfg(test)]
mod persona_tests;

#[cfg(test)]
mod start_tests;

pub const WIDTH: f32 = 640.;
pub const IN_CHARGE_OF: &str = "In charge of";
pub const NAME: &str = "Name";
/// The row with the new Alfonso's avatar and Another avatar beside it.
pub const AVATAR: &str = "Avatar";
pub const PERSONA: &str = "Persona";
pub const RUNS_ON: &str = "Runs on";
/// What a screen reader calls the two menus of the Runs on row.
pub const HARNESS_MENU: &str = "Harness";
pub const MODEL_MENU: &str = "Model";
pub const WORKS_IN: &str = "Works in";
pub const CHANGE: &str = "Change…";
pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close";
pub const TRY_AGAIN: &str = "Try again";
pub const BACK: &str = "Back";
pub const NEXT_HINT: &str = "Next";
pub const HIRE_HINT: &str = "Hire";
pub const TAKE_HINT: &str = "Take it";
pub const PURPOSE_PLACEHOLDER: &str = "What it looks after, in a sentence or two";
pub const READING_PERSONAS: &str = "Reading the personas…";
pub const NO_PERSONAS: &str = "The personas can't be read right now.";
pub const NOT_STOPPED: &str = "Closing this doesn't stop the hire.";
pub const PERSONA_TITLE: &str = "A persona for the new Fonso";

/// The head a hire reports to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub id: String,
    pub name: String,
}

/// Where the form hires into, with the names it reads as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub placement: Placement,
    /// The project's or the workspace's name.
    pub name: String,
    /// The Alfonso it reports to: a hire's project head, or the workspace
    /// head a new workspace head is put under. None reports to the person.
    pub head: Option<Head>,
    /// The workspace's folder, which a workspace head's Works in row names.
    /// None for a project, and where the registry doesn't say.
    pub folder: Option<String>,
    /// A project's folders on this computer, which its Starts in row offers
    /// ([`start`]). A workspace head's form doesn't read them.
    pub folders: Folders,
}

impl Place {
    /// What "Hire an Alfonso…" on project `id` offers: an Alfonso under its
    /// head, or its head when it has none, starting in one of `folders`.
    pub fn project(id: &str, name: &str, head: Option<Head>, folders: Folders) -> Self {
        let project = id.to_owned();
        Self {
            placement: if head.is_some() {
                Placement::Hire { project }
            } else {
                Placement::Head { project }
            },
            name: name.into(),
            head,
            folder: None,
            folders,
        }
    }

    /// What "Hire a workspace head…" on workspace `id` offers.
    pub fn cto(id: &str, name: &str, folder: Option<String>) -> Self {
        Self {
            placement: Placement::Cto {
                workspace: id.into(),
                reports_to: None,
            },
            name: name.into(),
            head: None,
            folder,
            folders: Folders::Unread,
        }
    }
}

pub fn title(placement: &Placement) -> &'static str {
    match placement {
        Placement::Cto { .. } => "Hire a workspace head",
        _ => "Hire a Fonso",
    }
}

/// Where it goes and whom it reports to, under the title. A workspace head's
/// form says whom it reports to in its own row.
pub fn subtitle(place: &Place) -> String {
    match (&place.placement, &place.head) {
        (Placement::Hire { .. }, Some(head)) => {
            format!("Into {} · reports to {}", place.name, head.name)
        }
        (Placement::Cto { .. }, _) => format!("On the {} workspace", place.name),
        _ => format!("Head of {} · reports to you", place.name),
    }
}

pub fn making_title(name: &str) -> String {
    format!("Hiring {name}")
}

pub fn hire_button(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        "Hire".into()
    } else {
        format!("Hire {name}")
    }
}

/// What a workspace head's Works in row says under the workspace's folder.
/// Only a workspace head's form has that row; a project's has Starts in
/// ([`start`]).
pub const WORKS_IN_NOTE: &str = "The workspace's folder. It reads every Fonso's board, asks and work here, and starts no \
     workers.";

/// The Works in row's folder: the workspace's, or a dash where the
/// registry doesn't say.
pub fn folder_words(place: &Place) -> String {
    place.folder.clone().unwrap_or_else(|| "\u{2014}".into())
}

/// The name the form starts with: the project's name for a head, and the
/// head's name with a number for a hire, each the first that no Alfonso in
/// `taken` has, within the 24 characters a name may have. A workspace head
/// starts with none: the person names each one for what it leads.
pub fn first_name(place: &Place, taken: &[&str]) -> String {
    let base = match (&place.placement, &place.head) {
        (Placement::Cto { .. }, _) => return String::new(),
        (Placement::Hire { .. }, Some(head)) => head.name.clone(),
        _ => place.name.clone(),
    };
    let numbered = matches!(place.placement, Placement::Hire { .. });
    let free = |name: &str| !taken.iter().any(|held| held.eq_ignore_ascii_case(name));
    let cut = |name: &str, room: usize| name.chars().take(room).collect::<String>();
    if !numbered && free(&cut(&base, 24)) {
        return cut(&base, 24);
    }
    (2..)
        .map(|n| {
            let suffix = format!("-{n}");
            format!("{}{suffix}", cut(&base, 24 - suffix.len()))
        })
        .find(|name| free(name))
        .expect("some number is free")
}

/// Whether `name` is a name Prefrontal takes: 1 to 24 characters.
pub fn name_fits(name: &str) -> bool {
    (1..=24).contains(&name.trim().chars().count())
}

/// A head's program index, or the starting index for older computers that
/// cannot list programs. A new computer's list can have a different order.
pub fn first_harness(head_harness: Option<&str>) -> usize {
    head_harness
        .and_then(|harness| HARNESSES.iter().position(|one| *one == harness))
        .unwrap_or(0)
}

/// What the form asks for before it can hire, while no model is picked.
pub const PICK_MODEL: &str = "Pick a model it runs.";

pub fn only_models(harness: &str) -> String {
    format!("Only models {} can run are listed.", harness_name(harness))
}

/// What the person wrote in the purpose field, as the hire sends it: none
/// for an empty field, which only a CTO may leave empty.
pub fn purpose_of(text: &str) -> Option<&str> {
    (!text.trim().is_empty()).then_some(text)
}

/// Why the form can't hire yet, in words, or none when one press hires.
pub fn missing(placement: &Placement, purpose: &str, name: &str) -> Option<&'static str> {
    if purpose_of(purpose).is_none() && !matches!(placement, Placement::Cto { .. }) {
        return Some("Say what it is in charge of.");
    }
    if purpose.trim().chars().count() > PURPOSE_MAX {
        return Some(PURPOSE_TOO_LONG);
    }
    if !name_fits(name) {
        return Some("Give it a name of 1 to 24 characters.");
    }
    None
}

pub const PURPOSE_TOO_LONG: &str = "What it is in charge of takes at most 500 characters.";

/// What the Reports to row says under "You": the new workspace head is at
/// the top.
pub const TOP_LEVEL: &str = "A top-level head. Choose another workspace head to put it under one.";

/// What the Reports to row says under the head a new workspace head reports
/// to, or under "You" with none.
pub fn reports_to_line(head: Option<&Head>) -> String {
    match head {
        Some(head) => format!(
            "{} briefs it and may hire under it. You can still talk to it directly.",
            head.name
        ),
        None => TOP_LEVEL.into(),
    }
}

/// The choices Reports to offers, in its menu's order: "You", then each of
/// `heads`, the workspace's heads, in the order given; and which one is
/// picked now, none when the picked head is no longer among them.
pub fn reports_to_rows(heads: &[Head], picked: Option<&Head>) -> (Vec<String>, Option<usize>) {
    let rows = std::iter::once(super::heads::YOU.to_owned())
        .chain(heads.iter().map(|head| head.name.clone()))
        .collect();
    let at = match picked {
        None => Some(0),
        Some(picked) => heads
            .iter()
            .position(|head| head.id == picked.id)
            .map(|at| at + 1),
    };
    (rows, at)
}

/// The persona's line under its title: what it is, and where it comes from.
pub fn persona_line(choice: &PersonaChoice) -> String {
    let source = match &choice.persona.source {
        PersonaSource::Builtin => Some("Built in."),
        _ => None,
    };
    [Some(choice.description.as_str()), source]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a hire may take `choice` whatever else is listed. A private
/// persona is offered by [`Form::hireable`], which knows its other versions.
fn hireable_persona(choice: &PersonaChoice) -> bool {
    choice.selectable
        && matches!(
            choice.persona.source,
            PersonaSource::Builtin | PersonaSource::Catalog { .. }
        )
}

fn is_private(choice: &PersonaChoice) -> bool {
    matches!(choice.persona.source, PersonaSource::Local { .. })
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Listing {
    #[default]
    Queued,
    InFlight,
    Read {
        choices: Choices,
        names: Vec<Offered>,
    },
    Failed(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reread {
    #[default]
    Idle,
    Queued,
    InFlight,
}

/// A new Fonso may start with its supervisor's model if offered. A proposal
/// or a pick already shown in the form may not be replaced without the
/// person choosing again.
#[derive(Debug)]
enum WantedModel {
    Preferred(Selection),
    Held(Selection),
}

fn selection_words(model: &Selection, names: &Names) -> String {
    let named = ModelRef {
        provider: model.provider.clone(),
        model: model.model.clone(),
    };
    chosen_model_words(model_words(&named, names), model)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Program {
    /// There is no previous choice. Only the selected computer can supply one.
    Waiting,
    /// A computer without a program list is tried by its model lists instead.
    FromModels(usize),
    /// A refresh must not pick again, but changing computers starts afresh.
    FromComputer,
    /// Explicit, inherited and restored choices outrank the computer's list.
    Chosen,
}

/// The form's choices besides its two fields: the persona, and the harness
/// and model it runs on.
#[derive(Debug)]
pub struct Form {
    pub place: Place,
    pub personas: Reading<PersonaChoices>,
    persona: Option<PersonaAt>,
    /// The persona picked before the form went to another computer, which
    /// stays picked when that computer lists the very same one.
    kept_persona: Option<(String, PersonaSource)>,
    /// A restored draft must not fall through to the current default if the
    /// saved persona or its version is no longer available.
    restoring_persona: bool,
    /// What is known of the private personas' versions.
    private: Follow,
    /// The persona picked is no longer in the list, so the person has to
    /// pick another.
    persona_gone: bool,
    harness: usize,
    program: Program,
    lists: [Listing; 3],
    /// The lists to read once more while what they said goes on showing.
    rereads: [Reread; 3],
    model: Option<Selection>,
    /// On a form’s own model, keep the recommendation separate from a
    /// person’s choice so a new list can update only the former.
    recommend_effort: bool,
    /// What to pick when the first list arrives from this computer.
    wanted_model: Option<WantedModel>,
    /// The proposal this hire changes, and what the form copies from it.
    proposal: Option<persona::FromProposal>,
    /// What each persona the Made of row has shown is made of, by the id
    /// it was read under.
    previews: std::collections::BTreeMap<String, Preview>,
    /// The last press's refusal and the first line for its local setup offer,
    /// if the computer couldn't ask. The words go when the form changes.
    refused: Option<(String, Option<String>)>,
    /// The avatar the new Alfonso is made with; none until one is drawn.
    avatar: Option<NewAvatar>,
    /// The folder a project hire's first chat starts in.
    start: start::Start,
    paired: Option<Box<start::PairedStart>>,
    /// An offer refused by the service or gone from the list needs a new pick.
    model_needs_pick: bool,
    /// The Catalog persona the form opened for, which this computer may not
    /// have installed yet ([`Form::ask_for_persona`]).
    asked: Option<PersonaChoice>,
    asked_private: Option<String>,
}

impl Form {
    /// A form for `place`, starting on the harness `harness` (an index into
    /// [`HARNESSES`]) and preferring `model` there when it is offered.
    pub fn new(place: Place, harness: usize, model: Option<Selection>) -> Self {
        let start = if place.in_project() {
            start::Start::new(None, &place.folders)
        } else {
            start::Start::default()
        };
        Self {
            place,
            personas: Reading::Queued,
            persona: None,
            kept_persona: None,
            restoring_persona: false,
            private: Follow::default(),
            persona_gone: false,
            harness: harness.min(HARNESSES.len() - 1),
            program: Program::FromModels(harness.min(HARNESSES.len() - 1)),
            lists: Default::default(),
            rereads: Default::default(),
            model: None,
            recommend_effort: false,
            wanted_model: model.map(WantedModel::Preferred),
            proposal: None,
            previews: Default::default(),
            refused: None,
            avatar: None,
            start,
            paired: None,
            model_needs_pick: false,
            asked: None,
            asked_private: None,
        }
    }

    /// Forgets what was read of the computer the form was on. The persona
    /// picked is remembered, and the harness and model start again from
    /// `harness` and `model`, as when a form opens.
    fn restart(&mut self, harness: usize, model: Option<Selection>) {
        self.restoring_persona = false;
        if let Some(choice) = self.persona() {
            self.kept_persona = Some((choice.persona.id.clone(), choice.persona.source.clone()));
        }
        self.personas = Reading::Queued;
        self.persona = None;
        self.private = Follow::default();
        self.persona_gone = false;
        self.harness = harness.min(HARNESSES.len() - 1);
        self.program = Program::FromModels(self.harness);
        self.lists = Default::default();
        self.rereads = Default::default();
        self.model = None;
        self.recommend_effort = false;
        self.wanted_model = model.map(WantedModel::Preferred);
        self.model_needs_pick = false;
        self.previews.clear();
        self.refused = None;
    }

    /// Puts a new hire on the paired computer called `computer`: its
    /// personas, models and folders are read from there from now on.
    pub fn go_there(&mut self, computer: Option<&str>, harness: usize, model: Option<Selection>) {
        self.restart(harness, model);
        self.start = start::Start::default();
        self.paired = Some(Box::new(start::PairedStart::new(
            computer,
            self.place.placement.clone(),
            None,
        )));
    }

    /// Puts a new hire back on this computer, whose folders of the project
    /// are `folders` now.
    pub fn come_here(&mut self, folders: Folders, harness: usize, model: Option<Selection>) {
        self.restart(harness, model);
        self.paired = None;
        self.start = start::Start::new(None, &folders);
        self.place.folders = folders;
    }

    /// The paired computer the form is on is connected again: everything is
    /// read from it anew, and what the person picked stays picked where the
    /// computer still offers it.
    pub fn read_there_again(&mut self, computer: Option<&str>) {
        let program = self.program;
        let picked = self.start.clone();
        let wanted = self
            .model
            .take()
            .map(WantedModel::Held)
            .or(self.wanted_model.take());
        let needs_pick = self.model_needs_pick;
        let recommend_effort = self.recommend_effort;
        self.go_there(computer, self.harness, None);
        self.program = program;
        self.wanted_model = wanted;
        self.model_needs_pick = needs_pick;
        self.recommend_effort = recommend_effort;
        self.start = picked;
        self.start.close();
    }

    /// The avatar the new Alfonso is made with, if one was drawn.
    pub fn avatar(&self) -> Option<&NewAvatar> {
        self.avatar.as_ref()
    }

    /// Takes `avatar` for the new Alfonso, in place of the one the form
    /// held. Like any change to the form, it clears the last refusal.
    /// Returns whether the form changed.
    pub fn pick_avatar(&mut self, avatar: NewAvatar) -> bool {
        if self.avatar.as_ref() == Some(&avatar) {
            return false;
        }
        self.avatar = Some(avatar);
        self.refused = None;
        true
    }

    pub fn proposal(&self) -> Option<&str> {
        self.proposal.as_ref().map(|from| from.ask.as_str())
    }

    /// Takes the answer to a read of the personas. One that reads them again
    /// and fails leaves the list as it is; one that succeeds leaves the pick
    /// on the same persona, for a private one on its newest version.
    pub fn finish_personas(&mut self, result: Result<PersonaChoices, Failure>) {
        let again = self.private.rereading();
        self.private.done();
        if again && result.is_err() && matches!(self.personas, Reading::Read(_)) {
            return;
        }
        let held = match self.persona {
            Some(PersonaAt::Choice(_)) if again => self.persona().cloned(),
            _ => None,
        };
        self.personas.finish(result);
        let Reading::Read(read) = &self.personas else {
            return;
        };
        self.private.check(read);
        if let Some(held) = held {
            self.persona = self
                .private
                .again(&read.choices, &held)
                .filter(|at| is_private(&held) || hireable_persona(&read.choices[*at]))
                .map(PersonaAt::Choice);
            self.persona_gone = self.persona.is_none();
            return;
        }
        if self.asked_private.is_some() {
            self.pick_asked_private();
            return;
        }
        if again && self.persona_gone {
            return;
        }
        self.persona_gone = false;
        // The proposal's own persona stays picked: it isn't among the
        // choices.
        if self.persona == Some(PersonaAt::Proposal) {
            return;
        }
        if self.proposal.is_some() {
            // Changing the name or folder must never silently select the
            // default persona when the proposed one can't be identified.
            self.persona = self.listed_proposal();
            return;
        }
        if self.asked.is_some() {
            self.persona = self.asked_listed().or(Some(PersonaAt::Asked));
            return;
        }
        let same = |choice: &PersonaChoice| {
            self.kept_persona.as_ref().is_some_and(|(id, source)| {
                choice.persona.id == *id && choice.persona.source == *source
            })
        };
        if std::mem::take(&mut self.restoring_persona) {
            self.persona = read
                .choices
                .iter()
                .enumerate()
                .position(|(at, choice)| same(choice) && self.hireable(at))
                .map(PersonaAt::Choice);
            self.persona_gone = self.persona.is_none();
            return;
        }
        self.persona = read
            .choices
            .iter()
            .enumerate()
            .position(|(at, choice)| same(choice) && self.hireable(at))
            .or_else(|| {
                read.choices
                    .iter()
                    .position(|choice| choice.is_default == Some(true) && hireable_persona(choice))
            })
            .or_else(|| read.choices.iter().position(hireable_persona))
            .or_else(|| (0..read.choices.len()).find(|at| self.hireable(*at)))
            .map(PersonaAt::Choice);
    }

    /// Whether the choice at `at` can be hired with now: a private persona
    /// only as the one version that stands for it.
    fn hireable(&self, at: usize) -> bool {
        let Reading::Read(read) = &self.personas else {
            return false;
        };
        read.choices.get(at).is_some_and(|choice| {
            hireable_persona(choice)
                || choice.selectable
                    && is_private(choice)
                    && self
                        .private
                        .rows(&read.choices)
                        .iter()
                        .any(|row| row.at == at && row.why.is_none())
        })
    }

    /// Whether the list holds a private persona, whose versions the form then
    /// has to know.
    pub fn has_private(&self) -> bool {
        matches!(&self.personas, Reading::Read(read) if private_personas::any(read))
    }

    /// Whether `versions` is something new to [`Form::set_versions`].
    pub fn learns(&self, versions: &Versions) -> bool {
        self.private.versions() != versions
    }

    /// Takes what is known of the private personas' versions. The pick moves
    /// to the newest version of the persona picked. False when nothing
    /// changed.
    pub fn set_versions(&mut self, versions: Versions) -> bool {
        let read = match &self.personas {
            Reading::Read(read) => Some(read),
            _ => None,
        };
        if !self.private.set(versions, read) {
            return false;
        }
        if let Some(read) = read
            && let Some(PersonaAt::Choice(at)) = self.persona
            && let Some(held) = read.choices.get(at).filter(|held| is_private(held))
        {
            self.persona = self
                .private
                .again(&read.choices, held)
                .map(PersonaAt::Choice);
        }
        self.pick_asked_private();
        true
    }

    /// Whether the personas have to be read now, for the first time or again.
    pub fn personas_due(&self) -> bool {
        self.personas == Reading::Queued || self.rereads_personas()
    }

    /// Whether a list already shown has to be read again. It stands until the
    /// answer.
    pub fn rereads_personas(&self) -> bool {
        self.private.due() && matches!(self.personas, Reading::Read(_))
    }

    /// Whether a list already shown is being read again.
    pub fn rereading_personas(&self) -> bool {
        self.private.rereading() && matches!(self.personas, Reading::Read(_))
    }

    /// That read is on its way.
    pub fn start_personas(&mut self) {
        self.personas.start();
        self.private.start();
    }

    /// The list read again says what the one held says.
    pub fn personas_unchanged(&mut self) {
        if !self.private.due() {
            self.private.done();
        }
    }

    /// Takes the refusal of a hire, by its code: one that says the persona is
    /// not what the list says has the list read again.
    pub fn persona_refused(&mut self, code: Option<&str>) {
        if code.is_some_and(|code| PERSONA_REFUSALS.contains(&code)) {
            self.private.ask_again();
        }
    }

    /// The version of the private persona picked, which the form shows and a
    /// press on Hire is for; none for any other persona.
    pub fn picked_version(&self) -> Option<String> {
        self.persona()?.slot()
    }

    /// The person opened the list: one that couldn't be read again for a
    /// newer version is asked for once more.
    pub fn list_opened(&mut self) {
        if let Reading::Read(read) = &self.personas {
            self.private.opened(read);
        }
    }

    /// What a persona of the list is called.
    pub fn persona_title<'a>(&'a self, choice: &'a PersonaChoice) -> &'a str {
        self.private.versions().title(&choice.persona)
    }

    /// The private personas that can't be picked, each by its name, with why.
    pub fn private_waiting(&self) -> Vec<(&str, Cow<'static, str>)> {
        let Reading::Read(read) = &self.personas else {
            return Vec::new();
        };
        self.private
            .rows(&read.choices)
            .into_iter()
            .filter_map(|row| {
                let choice = &read.choices[row.at];
                Some((self.private.versions().name(&choice.persona), row.why?))
            })
            .collect()
    }

    /// The persona picked among Prefrontal's choices, or the one the form
    /// opened for; none while the proposal's own persona is picked, or before
    /// the choices are read.
    pub fn persona(&self) -> Option<&PersonaChoice> {
        match (&self.personas, self.persona?) {
            (_, PersonaAt::Asked) => self.asked.as_ref(),
            (Reading::Read(read), PersonaAt::Choice(at)) => read.choices.get(at),
            _ => None,
        }
    }

    /// The personas the person may pick from, by their place in the list: the
    /// private ones after the rest, as the form groups them.
    pub fn persona_rows(&self) -> Vec<(usize, &PersonaChoice, bool)> {
        let Reading::Read(read) = &self.personas else {
            return Vec::new();
        };
        let mut rows: Vec<_> = read
            .choices
            .iter()
            .enumerate()
            .filter(|(at, _)| self.hireable(*at))
            .filter(|(_, choice)| {
                // A private persona is named by its version, so another of
                // its name is no matter.
                self.paired.is_none()
                    || is_private(choice)
                    || read
                        .choices
                        .iter()
                        .filter(|other| other.persona.id == choice.persona.id)
                        .count()
                        == 1
            })
            .map(|(at, choice)| (at, choice, self.persona == Some(PersonaAt::Choice(at))))
            .collect();
        rows.sort_by_key(|(_, choice, _)| is_private(choice));
        rows
    }

    /// Picks the persona at `at`: one of the choices the form lists, or the
    /// proposal's own. False when nothing changed.
    pub fn pick_persona(&mut self, at: PersonaAt) -> bool {
        if self.persona == Some(at) {
            return false;
        }
        let listed = match at {
            PersonaAt::Proposal => self.proposal_row().is_some(),
            PersonaAt::Asked => self.asked_row().is_some(),
            PersonaAt::Choice(at) => self.persona_rows().iter().any(|(row, ..)| *row == at),
        };
        if !listed {
            return false;
        }
        self.asked_private = None;
        self.persona = Some(at);
        self.persona_gone = false;
        self.refused = None;
        true
    }

    /// The personas' list in the order the form shows it: first the one
    /// Prefrontal doesn't list, the proposal's own or the one the form
    /// opened for.
    pub fn persona_order(&self) -> Vec<PersonaAt> {
        self.proposal_row()
            .map(|_| PersonaAt::Proposal)
            .into_iter()
            .chain(self.asked_row().map(|_| PersonaAt::Asked))
            .chain(
                self.persona_rows()
                    .iter()
                    .map(|(at, ..)| PersonaAt::Choice(*at)),
            )
            .collect()
    }

    /// ↑ and ↓ through the personas, stopping at either end.
    pub fn step_persona(&mut self, by: isize) -> Option<PersonaAt> {
        let rows = self.persona_order();
        if rows.is_empty() {
            return None;
        }
        let now = rows
            .iter()
            .position(|at| Some(*at) == self.persona)
            .unwrap_or(0);
        let next = rows[now.saturating_add_signed(by).min(rows.len() - 1)];
        self.pick_persona(next);
        Some(next)
    }

    pub fn harness(&self) -> &'static str {
        HARNESSES[self.harness]
    }

    /// Whether the form has a Reports to row: only a workspace head's does.
    pub fn picks_reports_to(&self) -> bool {
        self.paired.is_none() && matches!(self.place.placement, Placement::Cto { .. })
    }

    /// Puts the new workspace head under `head`, a workspace head of the same
    /// workspace, or with none at the top, reporting to the person. False
    /// when nothing changed or the form hires no workspace head.
    pub fn pick_reports_to(&mut self, head: Option<Head>) -> bool {
        if self.paired.is_some() {
            return false;
        }
        let Placement::Cto {
            workspace,
            reports_to,
        } = &self.place.placement
        else {
            return false;
        };
        if self.place.head == head {
            return false;
        }
        let id = head.as_ref().map(|head| head.id.clone());
        if *reports_to != id {
            self.place.placement = Placement::Cto {
                workspace: workspace.clone(),
                reports_to: id,
            };
        }
        self.place.head = head;
        self.refused = None;
        true
    }

    pub fn harness_at(&self) -> usize {
        self.harness
    }

    /// Called once on arrival at a computer. A head can supply its program
    /// before the list arrives, even if it is the first entry in HARNESSES.
    pub fn begin_program(&mut self, inherited: bool) {
        self.program = if inherited {
            Program::Chosen
        } else {
            Program::Waiting
        };
    }

    pub fn waiting_for_program(&self) -> bool {
        self.program == Program::Waiting
    }

    pub fn chosen_program(&self) -> Option<usize> {
        (self.program == Program::Chosen).then_some(self.harness)
    }

    /// `None` means the computer does not support listing programs. An
    /// empty or failed list is not that answer and leaves the form waiting.
    pub fn start_program(&mut self, program: Option<&str>) -> bool {
        if !self.waiting_for_program() {
            return false;
        }
        if let Some(name) = program {
            let Some(at) = HARNESSES.iter().position(|&id| id == name) else {
                return false;
            };
            self.harness = at;
            self.program = Program::FromComputer;
        } else {
            self.program = Program::FromModels(self.harness);
        }
        true
    }

    /// Picking another harness picks the first model it offers: the model the
    /// form started with belonged to the harness it started on.
    pub fn pick_harness(&mut self, at: usize) -> bool {
        if at >= HARNESSES.len() {
            return false;
        }
        let changed = self.waiting_for_program() || at != self.harness;
        self.program = Program::Chosen;
        if !changed {
            return false;
        }
        self.harness = at;
        self.wanted_model = None;
        // A list read before fills the form at once and is read again behind it.
        // A paired computer's is waited for: an answer that comes while its list
        // stands could be one from the computer picked before.
        if self.paired.is_none() && matches!(self.lists[at], Listing::Read { .. }) {
            self.queue_model_reread(at);
        } else {
            self.lists[at] = Listing::Queued;
            self.rereads[at] = Reread::Idle;
        }
        self.model_needs_pick = false;
        self.model = self.start_on_first_model();
        self.refused = None;
        true
    }

    /// The harnesses as the form's menu offers them, each by its name.
    pub fn harness_rows(&self) -> Vec<String> {
        HARNESSES
            .iter()
            .map(|harness| harness_name(harness))
            .collect()
    }

    /// The model picked, in words.
    pub fn model_words(&self, names: &Names) -> Option<String> {
        self.model().map(|model| selection_words(&model, names))
    }

    /// The model picked, as the Model field names it.
    pub fn model_label(&self, names: &Names) -> Option<Label> {
        let model = self.model()?;
        let mut label = label(self.models(), self.listed_model(&model)?, names)?;
        label.name = chosen_model_words(label.name, &model);
        Some(label)
    }

    /// What the field says quietly when the selected model still has an
    /// effort to pick, after applying any recommendation.
    pub fn model_effort_note(&self) -> Option<&'static str> {
        let selection = self.model()?;
        let choice = &self.offers_listed()?.models[self.listed_model(&selection)?];
        unchosen_effort(&selection, choice)
    }

    /// The harness whose models the window should read next, once.
    pub fn models_due(&self) -> Option<&'static str> {
        if self.waiting_for_program() {
            return None;
        }
        let at = self.harness;
        (self.lists[at] == Listing::Queued || self.rereads[at] == Reread::Queued)
            .then(|| self.harness())
    }

    /// Whether the current program's models are already being read.
    pub fn models_reading(&self) -> bool {
        self.lists[self.harness] == Listing::InFlight
            || self.rereads[self.harness] == Reread::InFlight
    }

    pub fn start_models(&mut self, harness: &str) {
        let Some(at) = HARNESSES.iter().position(|one| *one == harness) else {
            return;
        };
        if self.rereads[at] == Reread::Queued {
            self.rereads[at] = Reread::InFlight;
            return;
        }
        if self.paired.is_none() || (at == self.harness && self.lists[at] == Listing::Queued) {
            self.lists[at] = Listing::InFlight;
        }
    }

    /// Routing's list for `harness`. A failed read keeps one read before.
    pub fn finish_models(&mut self, harness: &str, result: Result<Choices, String>) -> bool {
        let Some(at) = HARNESSES.iter().position(|one| *one == harness) else {
            return false;
        };
        if self.paired.is_some()
            && (at != self.harness
                || (self.lists[at] != Listing::InFlight && self.rereads[at] != Reread::InFlight))
        {
            return false;
        }
        if self.rereads[at] == Reread::InFlight {
            self.rereads[at] = Reread::Idle;
        }
        let next = match result {
            Ok(choices) => {
                if matches!(&self.lists[at], Listing::Read { choices: held, .. } if *held == choices)
                {
                    return false;
                }
                Listing::Read {
                    names: offered(choices.clone()),
                    choices,
                }
            }
            Err(_) if matches!(self.lists[at], Listing::Read { .. }) => return false,
            Err(reason) => Listing::Failed(reason),
        };
        if self.lists[at] == next {
            return false;
        }
        self.lists[at] = next;
        if at == self.harness && self.offers_listed().is_some() {
            let wanted = self
                .model
                .take()
                .map(WantedModel::Held)
                .or(self.wanted_model.take());
            if !self.model_needs_pick {
                self.model = match wanted {
                    Some(WantedModel::Held(model)) => {
                        if self.listed_model(&model).is_some() {
                            Some(model)
                        } else {
                            self.model_needs_pick = true;
                            None
                        }
                    }
                    Some(WantedModel::Preferred(model)) if self.listed_model(&model).is_some() => {
                        Some(model)
                    }
                    _ => self.start_on_first_model(),
                };
            }
            self.leave_empty_harness();
        }
        true
    }

    /// Goes on to the next harness while nobody has picked one and the one
    /// shown has no model here, as on a new computer where its program isn't
    /// installed. With no model anywhere, the form is back where it started.
    fn leave_empty_harness(&mut self) {
        let Program::FromModels(started) = self.program else {
            return;
        };
        let empty =
            |list: &Listing| matches!(list, Listing::Read { names, .. } if names.is_empty());
        // A proposal names its harness, and a model that was refused is
        // picked again by the person.
        if self.proposal.is_some()
            || self.model_needs_pick
            || self.pending_models()
            || !empty(&self.lists[self.harness])
        {
            return;
        }
        self.harness = (1..HARNESSES.len())
            .map(|step| (self.harness + step) % HARNESSES.len())
            .find(|at| !empty(&self.lists[*at]))
            .unwrap_or(started);
        self.wanted_model = None;
        self.model = self.start_on_first_model();
    }

    fn models(&self) -> &[Offered] {
        match &self.lists[self.harness] {
            Listing::Read { names, .. } => names,
            _ => &[],
        }
    }

    /// The first model an account’s plan covers, at the program’s recommended effort.
    fn start_on_first_model(&mut self) -> Option<Selection> {
        self.recommend_effort = true;
        let models = self.models();
        self.plain_model_at(paid_fold::first(models.len(), |at| models[at].paid())?)
    }

    fn plain_model_at(&self, at: usize) -> Option<Selection> {
        let model = &self.models().get(at)?.model;
        (self.paired.is_none() || self.model_is_unique(at))
            .then(|| Selection::plain(&model.provider, &model.model))
    }

    fn listed_model(&self, model: &Selection) -> Option<usize> {
        let at = self.offers_listed()?.models.iter().position(|choice| {
            choice.provider == model.provider
                && choice.model == model.model
                && model
                    .variant
                    .as_ref()
                    .is_none_or(|picked| choice.variants.contains(picked))
                && model
                    .service_tier
                    .as_ref()
                    .is_none_or(|picked| choice.service_tiers.contains(picked))
        })?;
        (self.paired.is_none() || self.model_is_unique(at)).then_some(at)
    }

    fn model_is_unique(&self, at: usize) -> bool {
        let models = self.models();
        models.get(at).is_some_and(|offered| {
            models
                .iter()
                .filter(|other| other.model == offered.model)
                .count()
                == 1
        })
    }

    /// Retires a rejected model offer on the original paired form. Only the
    /// first refusal asks for a fresh list; that read never picks a model.
    pub fn refresh_refused_model(&mut self, making: &Making) -> bool {
        if self.paired.is_none()
            || making.proposal_outcome()
                != Some(ProposalHireOutcome::Refused {
                    code: "model_not_offered",
                    refresh: Some(RefusalRead::Models),
                })
            || self.proposal() != making.request.params()["proposal"].as_str()
            || self.harness() != making.harness
            || self
                .model()
                .is_none_or(|model| making.request.params()["model"] != serde_json::json!(model))
        {
            return false;
        }
        self.model = None;
        self.wanted_model = None;
        self.model_needs_pick = true;
        self.lists[self.harness] = Listing::Queued;
        self.rereads[self.harness] = Reread::Idle;
        true
    }

    /// What stands in place of the model list while it is read or empty, and
    /// whether that is a failure.
    pub fn models_notice(&self) -> Option<(&str, bool)> {
        match &self.lists[self.harness] {
            Listing::Queued | Listing::InFlight => Some(("Reading the models it can run…", false)),
            Listing::Failed(reason) => Some((reason, true)),
            Listing::Read { names, .. } if names.is_empty() => {
                Some(("No model is offered here.", false))
            }
            Listing::Read { .. } => None,
        }
    }

    /// The picked harness's whole list, including its models' efforts and speeds.
    pub fn offers_listed(&self) -> Option<&Choices> {
        match &self.lists[self.harness] {
            Listing::Read { choices, .. } => Some(choices),
            _ => None,
        }
    }

    /// Whether there are models to pick from: the list was read and isn't
    /// empty.
    pub fn lists_models(&self) -> bool {
        self.offers_listed()
            .is_some_and(|list| !list.models.is_empty())
    }

    pub fn pending_models(&self) -> bool {
        self.offers_listed().is_some_and(|list| {
            list.empty_reason == Some(crate::wire::head_model::EmptyReason::ListPending)
        })
    }

    /// Has the lists read again that are empty because routing may not see
    /// some keys, each once its harness is picked. The form goes on saying so
    /// until the new list comes. Only this computer's lists: what a paired
    /// one keeps from its routing is changed there.
    pub fn reread_withheld_models(&mut self) {
        if self.paired.is_some() {
            return;
        }
        for at in 0..self.lists.len() {
            if matches!(&self.lists[at], Listing::Read { choices, .. } if choices.withheld().is_some())
            {
                self.queue_model_reread(at);
            }
        }
    }

    fn queue_model_reread(&mut self, at: usize) {
        if self.rereads[at] == Reread::Idle {
            self.rereads[at] = Reread::Queued;
        }
    }

    /// Asks for a fresh list without taking the previous answer out of sight.
    pub fn reread_models(&mut self) {
        if matches!(self.lists[self.harness], Listing::Read { .. }) {
            self.queue_model_reread(self.harness);
        }
    }

    /// The form is opened again after the person left it for another page, such as
    /// Sign-ins & keys. What they did there can change the models of every program,
    /// so each list is read again once its program is picked.
    pub fn resume_models(&mut self) {
        if !self.waiting_for_program() {
            self.program = Program::Chosen;
        }
        self.lists = Default::default();
        self.rereads = Default::default();
        self.previews
            .retain(|_, preview| *preview != Preview::Reading);
    }

    pub fn empty_models(&self, computer: Option<&str>) -> Option<super::empty_models::Notice> {
        super::empty_models::for_list(self.offers_listed()?, self.harness(), computer)
    }

    /// Takes the picker choice only while routing offers that exact model,
    /// effort and speed. False when nothing changed.
    pub fn pick_selection(&mut self, model: &Selection) -> bool {
        if self.model.as_ref() == Some(model) || self.listed_model(model).is_none() {
            return false;
        }
        self.model = Some(model.clone());
        self.recommend_effort = model.variant.is_none();
        self.program = Program::Chosen;
        self.model_needs_pick = false;
        self.refused = None;
        true
    }

    pub fn pick_model(&mut self, at: usize) -> bool {
        self.plain_model_at(at)
            .is_some_and(|model| self.pick_selection(&model))
    }

    /// The picker edits the choice, not the recommendation the form supplies.
    pub fn model_for_picker(&self) -> Option<&Selection> {
        self.model.as_ref()
    }

    pub fn model(&self) -> Option<Selection> {
        let picked = self.model.clone()?;
        match self.offers_listed() {
            Some(list) if self.recommend_effort => Some(list.with_recommended_effort(picked)),
            _ => Some(picked),
        }
    }

    /// The edit of a field clears the last refusal: it spoke of what the
    /// form held then.
    pub fn edited(&mut self) {
        self.refused = None;
    }

    pub fn refused(&self) -> Option<&str> {
        self.refused.as_ref().map(|(words, _)| words.as_str())
    }

    pub fn refusal_before_setup(&self) -> Option<&str> {
        self.refused.as_ref()?.1.as_deref()
    }

    pub fn clear_cannot_ask(&mut self) -> bool {
        if self.refusal_before_setup().is_none() {
            return false;
        }
        self.refused = None;
        true
    }

    /// Why one press can't hire yet: a field the person must fill, a choice
    /// still being read, or a folder to start in still to choose.
    pub fn blocked(&self, purpose: &str, name: &str) -> Option<&'static str> {
        missing(&self.place.placement, purpose, name)
            .or_else(|| self.catalog_picked().then_some(PROPOSED_CATALOG))
            .or_else(|| self.persona_blocked())
            .or_else(|| {
                (self.persona().is_none() && self.proposal_persona().is_none())
                    .then_some(READING_PERSONAS)
            })
            .or_else(|| self.model().is_none().then_some(PICK_MODEL))
            .or_else(|| self.folder_blocked())
    }

    /// Why the persona picked can't be hired with now: it is gone, or a newer
    /// version of it isn't in the list yet.
    fn persona_blocked(&self) -> Option<&'static str> {
        if self.persona_gone {
            return Some(if self.paired.is_some() {
                private_personas::GONE_THERE
            } else {
                private_personas::GONE_HERE
            });
        }
        match (&self.personas, self.persona) {
            (Reading::Read(read), Some(PersonaAt::Choice(at)))
                if self.persona().is_some_and(is_private) && !self.hireable(at) =>
            {
                Some(match self.private.why(&read.choices, at) {
                    Cow::Borrowed(why) => why,
                    // Said with the computer's name in the list; the form
                    // names that computer in a row of its own.
                    Cow::Owned(_) => private_personas::CANT_TELL,
                })
            }
            _ => None,
        }
    }

    /// The hire one press on Hire authorises, under a new `key`, or none
    /// while the form can't hire.
    pub fn request(
        &self,
        purpose: &str,
        name: &str,
        key: impl FnOnce() -> String,
    ) -> Option<(Operation, Request, String)> {
        if self.blocked(purpose, name).is_some() {
            return None;
        }
        let name = name.trim().to_owned();
        let (persona, configuration) = self.hire_persona()?;
        let hire = Hire {
            // A hire's tag is its name, as in every hire Prefrontal's samples
            // make; a changed proposal keeps the head's own.
            tag: self
                .proposal
                .as_ref()
                .map_or_else(|| name.clone(), |from| from.tag.clone()),
            name: name.clone(),
            persona,
            configuration,
            purpose: purpose_of(purpose).map(str::to_owned),
            harness: self.harness().into(),
            model: self.model()?,
            placement: self.place.placement.clone(),
            proposal: self.proposal().map(str::to_owned),
            avatar: self.avatar.clone(),
            start_folder: self.start_folder(),
        };
        let request = wire::hire(&hire, &key());
        Some((request.operation(), request, name))
    }

    /// A refusal brings the form back with its words; the next press sends
    /// a new hire under a new key.
    pub fn refuse(&mut self, words: String) {
        self.refuse_here(words, None);
    }

    pub fn refuse_here(&mut self, words: String, setup_first: Option<String>) {
        self.refused = Some((words, setup_first));
    }
}

/// A hire on its way, or what Prefrontal answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Making {
    pub name: String,
    /// Exactly what was sent, which Try again sends again.
    request: Request,
    harness: String,
    /// The head it reports to; it has one more step, telling the head.
    head: Option<String>,
    /// The steps that make the workspace or project the hire goes into,
    /// when the same press makes them first, and whether they are done.
    place: Vec<String>,
    placed: bool,
    prior_uncertain: bool,
    /// An earlier send of the same request got no answer.
    lost_before: bool,
    /// The paired computer a new hire was sent to, by name; none for one on
    /// this computer, and for a proposal's, whose page names no computer.
    computer: Option<String>,
    /// Prefrontal says it tries the failed step again by itself.
    retrying: bool,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Sending,
    /// No answer came back: how far it got isn't known.
    Lost,
    /// The hire certainly never left this app, and neither did an earlier
    /// press of it that got no answer.
    Unsent,
    Answered(Hired),
}

/// No answer came back to a hire: it may have been made.
const NO_ANSWER: &str = "No answer came, so it isn't known how far the hire got. Try again carries on with the same \
     hire.";

pub const HIRE_UNCONFIRMED: &str =
    "The hire hasn't been confirmed. Check the list of Fonsos before trying again.";

/// A read a definitive refusal warrants on the same paired opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalRead {
    Models,
    Folders,
}

/// Whether an edited proposal still owns its dispatched hire. A refusal of
/// an identical retry cannot disprove an earlier possible write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalHireOutcome<'a> {
    Sending,
    Started,
    Refused {
        code: &'a str,
        refresh: Option<RefusalRead>,
    },
    Unconfirmed,
    /// The hire certainly never left this app.
    Unsent,
    Abandoned,
}

impl<'a> ProposalHireOutcome<'a> {
    /// The proposal stays reserved even after its window closes. Interpret
    /// the receipt the same way there and in the open form.
    pub fn received(result: &'a Result<Hired, Failure>, prior_uncertain: bool) -> Self {
        match result {
            Ok(hired) => Self::answered(hired, prior_uncertain),
            Err(Failure::Refused(code)) => Self::refusal(code, prior_uncertain),
            Err(Failure::CannotAsk) => {
                Self::refusal(crate::wire::projects::PRESENCE_UNAVAILABLE, prior_uncertain)
            }
            Err(Failure::Unsent) if !prior_uncertain => Self::Unsent,
            Err(Failure::Unanswered | Failure::Unsent) => Self::Unconfirmed,
        }
    }

    fn answered(hired: &'a Hired, prior_uncertain: bool) -> Self {
        match hired {
            Hired::Failed { .. } => Self::Unconfirmed,
            Hired::Started { .. } => Self::Started,
            Hired::Abandoned { .. } => Self::Abandoned,
            Hired::Refused { code, .. } => Self::refusal(code, prior_uncertain),
        }
    }

    fn refusal(code: &'a str, prior_uncertain: bool) -> Self {
        if prior_uncertain {
            return Self::Unconfirmed;
        }
        Self::Refused {
            code,
            refresh: match code {
                "model_not_offered" => Some(RefusalRead::Models),
                "folder_missing"
                | "folder_not_approved"
                | "folder_not_on_this_computer"
                | "workspace_root_not_approved"
                | "workspace_root_not_on_this_computer"
                | "workspace_root_unset" => Some(RefusalRead::Folders),
                _ => None,
            },
        }
    }
}

/// The mark beside a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Done,
    Failed,
    /// Not reported done: waiting, or not reached.
    Open,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepLine {
    pub words: String,
    pub mark: Mark,
    /// Why it failed, under a failed step.
    pub note: Option<String>,
    /// Prefrontal's own sentence for the cause, under the note.
    pub detail: Option<String>,
}

impl StepLine {
    pub fn spoken(&self) -> String {
        let mark = match self.mark {
            Mark::Done => "done",
            Mark::Failed => "failed",
            Mark::Open => "not done",
        };
        match (&self.note, &self.detail) {
            (Some(note), Some(detail)) => format!("{}, {mark}: {note} {detail}", self.words),
            (Some(note), None) => format!("{}, {mark}: {note}", self.words),
            (None, _) => format!("{}, {mark}", self.words),
        }
    }
}

impl Making {
    pub fn new(name: String, request: Request, head: Option<String>) -> Self {
        let harness = request.params()["harness"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        Self {
            name,
            request,
            harness,
            head,
            place: Vec::new(),
            placed: false,
            prior_uncertain: false,
            lost_before: false,
            computer: None,
            retrying: false,
            state: State::Sending,
        }
    }

    /// The hire goes to the paired computer called `computer`.
    pub fn on(mut self, computer: Option<&str>) -> Self {
        self.computer = computer.map(str::to_owned);
        self
    }

    /// The paired computer the hire goes to is called `computer` now.
    pub fn rename_computer(&mut self, computer: &str) {
        if self.computer.is_some() {
            self.computer = Some(computer.to_owned());
        }
    }

    /// Lists `steps`, which make the place the hire goes into, before the
    /// hire's own steps.
    pub fn with_place(mut self, steps: Vec<String>) -> Self {
        self.place = steps;
        self
    }

    /// The place the hire goes into is made.
    pub fn placed(&mut self) {
        self.placed = true;
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    /// The hire `was` was refused with nothing made, and goes again as `next`.
    /// What the person tries again later is that one.
    pub fn goes_as(&mut self, was: &Request, next: Request) {
        if *was == self.request && self.state == State::Sending {
            self.request = next;
        }
    }

    /// Takes the answer to `request`; false for an answer to another send.
    /// That the Fonso started also settles a failed step of the same Fonso:
    /// Prefrontal carried the hire on by itself.
    pub fn finish(&mut self, request: &Request, result: Result<Hired, Failure>) -> bool {
        let carried_on = matches!(&result, Ok(Hired::Started { agent })
            if self.failed_agent() == Some(agent.as_str()));
        if *request != self.request || self.state != State::Sending && !carried_on {
            return false;
        }
        self.retrying = false;
        self.state = match result {
            Ok(hired) => State::Answered(hired),
            // Both the call and its reply can carry a refusal code. Neither
            // settles an earlier unanswered or partially completed attempt.
            Err(Failure::Refused(code)) => State::Answered(Hired::Refused { code, detail: None }),
            Err(Failure::CannotAsk) => State::Answered(Hired::Refused {
                code: crate::wire::projects::PRESENCE_UNAVAILABLE.to_owned(),
                detail: None,
            }),
            Err(Failure::Unsent) if !self.prior_uncertain => State::Unsent,
            Err(Failure::Unanswered | Failure::Unsent) => State::Lost,
        };
        true
    }

    /// Try again sends the very request that failed or got no answer, under
    /// its key, so Prefrontal carries the same hire on from where it stopped.
    pub fn retry(&self) -> Option<(Operation, Request)> {
        let again = match &self.state {
            State::Lost | State::Answered(Hired::Failed { .. }) => true,
            State::Answered(Hired::Refused { code, .. })
                if self.outlives_refusal() && self.prior_uncertain =>
            {
                !matches!(code.as_str(), "proposal_not_open" | "ask_revised")
            }
            _ => false,
        };
        again.then(|| (self.request.operation(), self.request.clone()))
    }

    pub fn resend(&mut self) {
        if self.is_proposal() && !self.can_retry() {
            return;
        }
        self.prior_uncertain = true;
        self.lost_before |= self.state == State::Lost;
        self.retrying = false;
        self.state = State::Sending;
    }

    /// Whether a refusal of a repeated send leaves the hire open: it says
    /// nothing of an earlier send that may have arrived. A hire on this
    /// computer goes back to its form instead.
    fn outlives_refusal(&self) -> bool {
        self.is_proposal() || self.computer.is_some()
    }

    /// Why the computer refused a repeated send, in words, while an earlier
    /// one may still have arrived.
    pub fn refused_again(&self) -> Option<String> {
        match &self.state {
            State::Answered(Hired::Refused { code, detail })
                if self.computer.is_some() && self.prior_uncertain =>
            {
                Some(self.refusal(code, detail.as_deref()))
            }
            _ => None,
        }
    }

    /// Whether the refusal is about the folder the hire named, so the
    /// computer's folders are read again.
    pub fn refused_folder(&self) -> bool {
        self.refusal_code().is_some_and(|code| {
            matches!(
                ProposalHireOutcome::refusal(code, false),
                ProposalHireOutcome::Refused {
                    refresh: Some(RefusalRead::Folders),
                    ..
                }
            )
        })
    }

    fn is_proposal(&self) -> bool {
        self.request.op() == crate::wire::Op::CoreAgentHire
            && self.request.params()["proposal"].is_string()
    }

    /// The served code of a refusal, not the code of a failed step. It is
    /// still available after a retry, even when the outcome stays uncertain.
    pub fn refusal_code(&self) -> Option<&str> {
        match &self.state {
            State::Answered(Hired::Refused { code, .. }) => Some(code),
            _ => None,
        }
    }

    pub fn proposal_outcome(&self) -> Option<ProposalHireOutcome<'_>> {
        use ProposalHireOutcome as Outcome;
        if !self.is_proposal() {
            return None;
        }
        Some(match &self.state {
            State::Sending => Outcome::Sending,
            State::Lost => Outcome::Unconfirmed,
            State::Unsent => Outcome::Unsent,
            State::Answered(hired) => Outcome::answered(hired, self.prior_uncertain),
        })
    }

    /// The refusal that sends the person back to the form, in words, or that
    /// the hire was never sent.
    pub fn refused(&self) -> Option<String> {
        if self.outlives_refusal() && self.prior_uncertain {
            return None;
        }
        match &self.state {
            State::Answered(Hired::Refused { code, detail }) => {
                Some(self.refusal(code, detail.as_deref()))
            }
            State::Unsent => Some(super::details_dialog::NOT_SENT.into()),
            _ => None,
        }
    }

    pub fn started(&self) -> Option<&str> {
        match &self.state {
            State::Answered(Hired::Started { agent }) => Some(agent),
            _ => None,
        }
    }

    fn model_words(&self) -> String {
        let model = &self.request.params()["model"];
        let model = ModelRef {
            provider: model["provider"].as_str().unwrap_or_default().into(),
            model: model["model"].as_str().unwrap_or_default().into(),
        };
        model_words(&model, &Names::default())
    }

    /// A refusal's code in the app's words. `detail` is Prefrontal's own
    /// word under some codes, such as why the identity was refused.
    pub fn refusal(&self, code: &str, detail: Option<&str>) -> String {
        // A refusal creates no agent. A failed step can leave one partly
        // created. The project or workspace may already have been made.
        let repeated = self.computer.is_some() && self.prior_uncertain;
        let fallback = if matches!(self.state, State::Answered(Hired::Refused { .. })) && !repeated
        {
            let sent = self.request.params();
            // Proposals and the store use this code too, without the
            // Catalog restriction. Only this specific reply identifies it.
            if code == "placement_not_allowed"
                && detail == Some(CATALOG_NEEDS_PROJECT)
                && sent["placement"]["role"] == "workspace_head"
                && sent["persona"]["package"]
                    .as_str()
                    .is_some_and(|p| !p.is_empty() && !p.starts_with("local:"))
            {
                return "This version of Agent Coordination can’t hire a workspace head from the Catalog.".into();
            }
            if self.place.is_empty() {
                "The hire was refused. Nothing was created."
            } else {
                "The hire was refused."
            }
        } else {
            FAILED
        };
        reason(
            code,
            detail,
            &self.name,
            &self.harness,
            &self.model_words(),
            self.head.as_deref(),
            self.computer.as_deref(),
            fallback,
        )
    }

    /// The steps, each marked as Prefrontal reported it.
    pub fn steps(&self) -> Vec<StepLine> {
        let mut steps = vec![
            (Step::Identity, format!("Make {}", self.name)),
            (Step::Persona, "Give it its persona and purpose".into()),
            (
                Step::Chat,
                format!("Start its first chat on {}", harness_name(&self.harness)),
            ),
            (
                Step::Note,
                "Tell it who hired it and who it reports to".into(),
            ),
        ];
        if let Some(head) = &self.head {
            steps.push((Step::Supervisor, format!("Tell {head} it has started")));
        }
        let failed_at = match &self.state {
            State::Answered(Hired::Failed { step, .. }) => {
                steps.iter().position(|(one, _)| one == step)
            }
            _ => None,
        };
        let all_done = matches!(self.state, State::Answered(Hired::Started { .. }));
        // The hire goes only once its place is made, so any answer to it
        // means the place's steps are done.
        let placed = self.placed || matches!(self.state, State::Lost | State::Answered(_));
        let place = self.place.iter().map(|words| StepLine {
            words: words.clone(),
            mark: if placed { Mark::Done } else { Mark::Open },
            note: None,
            detail: None,
        });
        place
            .chain(steps.into_iter().enumerate().map(|(at, (step, words))| {
                let (mark, note) = match (failed_at, &self.state) {
                    _ if all_done => (Mark::Done, None),
                    (Some(failed), State::Answered(Hired::Failed { code, .. })) => {
                        if at < failed {
                            (Mark::Done, None)
                        } else if at == failed {
                            (Mark::Failed, Some(self.refusal(code, None)))
                        } else {
                            (Mark::Open, None)
                        }
                    }
                    _ => (Mark::Open, None),
                };
                let detail = match &self.state {
                    State::Answered(Hired::Failed { detail, .. })
                        if mark == Mark::Failed && matches!(step, Step::Chat | Step::Note) =>
                    {
                        sentence(detail.as_deref()).map(str::to_owned)
                    }
                    _ => None,
                };
                StepLine {
                    words,
                    mark,
                    note,
                    detail,
                }
            }))
            .collect()
    }

    /// The line under the steps: what exists now, or what is going on.
    pub fn summary(&self) -> Option<String> {
        let stands = self.stands()?;
        Some(if self.retrying {
            format!("{stands} {RETRIED}")
        } else {
            stands
        })
    }

    fn stands(&self) -> Option<String> {
        if self.proposal_outcome() == Some(ProposalHireOutcome::Unconfirmed) {
            return Some(HIRE_UNCONFIRMED.into());
        }
        let name = &self.name;
        Some(match &self.state {
            State::Sending => match &self.computer {
                Some(computer) => format!("{name} starts on {computer}."),
                None => format!("Making {name}…"),
            },
            State::Lost => NO_ANSWER.into(),
            State::Answered(Hired::Started { .. }) => format!("{name} is hired."),
            State::Answered(Hired::Failed {
                step, code, agent, ..
            }) => match step {
                // Its identity can already stand in the list when the step
                // that makes it breaks off.
                Step::Check | Step::Identity if agent.is_some() => {
                    format!("{name} exists, but isn't set up yet.")
                }
                Step::Check | Step::Identity => format!("{name} isn't made yet."),
                Step::Persona => format!("{name} exists, without its persona yet."),
                Step::Chat => format!("{name} exists, with no chat yet."),
                Step::Note => format!("{name} has its chat, but doesn't know yet who hired it."),
                Step::Supervisor => format!(
                    "{name} has started. {} hasn't been told yet.",
                    self.head.as_deref().unwrap_or("Its head")
                ),
                Step::Other(_) => self.refusal(code, None),
            },
            State::Answered(Hired::Abandoned { .. }) => {
                "This hire was stopped, so it won't carry on.".into()
            }
            State::Answered(Hired::Refused { .. })
                if self.computer.is_some() && self.prior_uncertain =>
            {
                if self.lost_before {
                    NO_ANSWER
                } else {
                    HIRE_UNCONFIRMED
                }
                .into()
            }
            State::Unsent | State::Answered(Hired::Refused { .. }) => return None,
        })
    }

    /// Whether the page offers Try again.
    pub fn can_retry(&self) -> bool {
        self.retry().is_some()
    }
}

const FAILED: &str = "The hire couldn't be made.";
/// Refusals that say the persona is no longer what the form's list says.
const PERSONA_REFUSALS: [&str; 3] = [
    private_personas::MISSING,
    "hire_local_persona_ambiguous",
    "hire_persona_changed",
];
/// Prefrontal goes on with a hire whose step failed.
const RETRIED: &str = "It's tried again by itself.";
const CATALOG_NEEDS_PROJECT: &str = "A catalog persona needs a project. Hire it into a project, or give the workspace head a built-in or local persona.";

/// Every refusal and failure code Prefrontal's hire samples hold, in the
/// app's words. `name` is the hire's, `harness` and `model` what it was to run
/// on, `head` the Alfonso it was to report to.
pub fn refusal(
    code: &str,
    detail: Option<&str>,
    name: &str,
    harness: &str,
    model: &str,
    head: Option<&str>,
) -> String {
    reason(code, detail, name, harness, model, head, None, FAILED)
}

/// `computer` names the paired computer the hire went to, in every sentence
/// that says "this computer" of one made here.
#[allow(clippy::too_many_arguments)]
fn reason(
    code: &str,
    detail: Option<&str>,
    name: &str,
    harness: &str,
    model: &str,
    head: Option<&str>,
    computer: Option<&str>,
    fallback: &str,
) -> String {
    let harness = harness_name(harness);
    let on = computer.unwrap_or("this computer");
    match (code, computer) {
        ("folder_not_on_this_computer", Some(there)) => {
            return format!(
                "The new Fonso needs a project folder on {there}. Choose a folder there or hire on another computer."
            );
        }
        ("folder_not_approved", Some(there)) => {
            return format!(
                "The project's folder isn't approved on {there} yet. Approve it in Projects first."
            );
        }
        ("hire_catalog_pick_required", Some(there)) => {
            return format!(
                "This persona asks you to choose options when it's installed. Install it on {there} first, then hire it."
            );
        }
        _ => {}
    }
    match code {
        "caller_not_admitted" => format!("This app isn't allowed to hire on {on}."),
        "folder_missing" => format!("The project's folder can't be found on {on}."),
        "folder_not_on_this_computer" => "The new Fonso needs a project folder on the computer where it will run. Choose a folder there or hire on another computer.".into(),
        "folder_not_approved" => {
            "The project's folder isn't approved yet. Approve it in Projects first.".into()
        }
        // The folder the hire named to start in isn't one of the project's.
        "invalid_start_folder" => "That folder is no longer in the project. Choose another.".into(),
        "harness_not_supported" => format!("{harness} can't run a hired Fonso. Pick another."),
        "hire_catalog_pick_required" => "This persona asks you to choose options when it's installed. Install it from the Catalog first, then hire it.".into(),
        "identity_key_conflict" => {
            "This hire clashes with an earlier one. Close this and start the hire again.".into()
        }
        "identity_pending" | "hire_catalog_identity_pending" => {
            format!("{name}'s name isn't confirmed yet. Try again in a moment.")
        }
        "identity_refused" if detail == Some("name_taken") => {
            "Another Fonso in this workspace already has that name.".into()
        }
        // Prefrontal's own check of the name, before Entorhinal's: the same
        // cause, so the same words, here and on the phone.
        "name_conflict" => "Another Fonso in this workspace already has that name.".into(),
        "identity_refused" => format!("{name} couldn't be made under that name."),
        // A project registered in a terminal belongs to no workspace, and a
        // Fonso is hired into one.
        "project_unknown" => format!(
            "This project is new, and {on} doesn\u{2019}t know it yet. Hire again in a moment."
        ),
        "unresolved_workspace" => "This project isn\u{2019}t in a workspace yet. Open it under \
                                   Projects & Workspaces, choose Move to, then hire again."
            .into(),
        // Entorhinal's: hiring installs the persona's package, and one
        // installation at a time can wait to become active.
        "install_review_pending" => format!("Another installation on {on} hasn't finished yet. Try again once it has."),
        "invalid_params" => {
            "This hire couldn't be read. Close this and start the hire again.".into()
        }
        "invalid_supervisor" => "It can't report to that Fonso: a workspace head reports only to a head in its own workspace.".into(),
        "model_not_offered" => format!("{harness} doesn't offer {model} right now."),
        // The second is the same step for a persona from the Catalog.
        "persona_failed" | "hire_catalog_activation_pending" => {
            "Its persona couldn't be set.".into()
        }
        private_personas::MISSING => private_personas::gone(on),
        // Two personas the person made have one name.
        "hire_local_persona_ambiguous" => {
            format!("More than one persona on {on} has that name. Pick one again.")
        }
        "hire_persona_changed" => {
            "This persona changed in the meantime. Pick it again, then hire.".into()
        }
        "persona_dependency_missing" => {
            format!(
                "Something this persona needs isn\u{2019}t installed on {on}. Install it, then \
                 hire."
            )
        }
        "persona_not_ready" => explained(detail, "Its persona isn't ready to use yet."),
        "persona_not_head_persona" => {
            "That persona can't be a Fonso's. Pick another persona.".into()
        }
        "placement_not_allowed" => "Agent Coordination doesn’t allow this hire in the selected role.".into(),
        "workspace_head_persona_not_installed" => "Install this persona from the Catalog before hiring a workspace head.".into(),
        "placement_taken" => explained(detail, "That place already has a Fonso in it."),
        "project_has_no_head" => {
            "The project has no head for it to report to. Hire the head first.".into()
        }
        "proposal_not_open" => {
            "The proposal is no longer open, so this hire can't answer it.".into()
        }
        "purpose_required" => "Say what it is in charge of.".into(),
        "purpose_too_long" => PURPOSE_TOO_LONG.into(),
        "request_key_conflict" | "request_key_reserved" => {
            "This hire can't be sent as it is. Close this and start the hire again.".into()
        }
        "runner_unavailable" => {
            explained(detail, &format!("{harness} isn't running on {on} right now."))
        }
        "runner_busy" => explained(
            detail,
            &format!("{harness} is busy right now. Try again in a moment."),
        ),
        "runner_unsupported" => format!("{harness} can't run {model} for this account right now."),
        "start_failed" => explained(detail, "Its first chat didn't start."),
        "rootless_workspace_unavailable" => format!("Its own working folder couldn't be made on {on}, so its first chat didn't start. Try again."),
        "store_error" => "The hire couldn't be saved. Try again in a moment.".into(),
        "note_failed" => "Its first note didn't arrive.".into(),
        "notice_failed" => format!("{} wasn't told.", head.unwrap_or("Its head")),
        code if crate::wire::not_offered(code) => {
            format!("Who it reports to can't be set on {on} yet.")
        }
        "placement_root_changed" => {
            "The project's folders changed while it was hired. Try again.".into()
        }
        "supervisor_cycle" => {
            "It can't report to that Fonso: that would make a loop in who reports to whom.".into()
        }
        "workspace_head_hierarchy_unavailable" => {
            "A workspace head can’t report to another workspace head yet.".into()
        }
        "workspace_root_not_approved" => {
            "The workspace's folder isn't approved yet. Approve it in Projects first.".into()
        }
        "workspace_root_not_on_this_computer" => {
            "The workspace's folder is on another computer. Hire its workspace head there.".into()
        }
        "workspace_root_unset" => "Set this workspace's folder on its computer first.".into(),
        "hire_abandoned" => "This hire was stopped, so it won't carry on.".into(),
        _ => fallback.into(),
    }
}

/// Agent Coordination's own sentence for a code that has several causes, or
/// `ours` where it gives none. A word alone, such as `name_taken`, is no sentence.
fn explained(detail: Option<&str>, ours: &str) -> String {
    sentence(detail).unwrap_or(ours).to_owned()
}

/// A `detail` that is a sentence for the person, not a word for the app.
fn sentence(detail: Option<&str>) -> Option<&str> {
    detail.map(str::trim).filter(|said| said.contains(' '))
}

/// Why a hire can't be started from a place, in words, or none when it can:
/// a CTO needs its workspace's folder set and approved on this computer.
pub fn cto_blocked(folder_set: bool, approved: bool) -> Option<&'static str> {
    (!folder_set || !approved).then_some("Set this workspace's folder on its computer first.")
}

/* -------------------------------------------------------------- purpose */

pub const PURPOSE: &str = "Purpose";
pub const REPORTS_TO: &str = "Reports to";
pub const OPEN: &str = "Open";
pub const SAVE: &str = "Save";
pub const NO_PURPOSE: &str = "Not said";

pub fn head_of(project: &str) -> String {
    format!("Head of {project}")
}

/// What Save on the Purpose row sends: none, to clear it, only for an
/// Alfonso that isn't a hire; a hire's purpose can't be cleared.
pub fn purpose_change(
    agent: &str,
    text: &str,
    hire: bool,
) -> Result<(Operation, Request), &'static str> {
    if text.trim().chars().count() > PURPOSE_MAX {
        return Err(PURPOSE_TOO_LONG);
    }
    let purpose = purpose_of(text);
    if purpose.is_none() && hire {
        return Err("A hire needs something it is in charge of.");
    }
    let request = wire::set_purpose(agent, purpose);
    Ok((request.operation(), request))
}

pub fn purpose_refusal(failure: &Failure) -> &'static str {
    match failure {
        Failure::Refused(code) => match code.as_str() {
            "purpose_required" => "A hire needs something it is in charge of.",
            "purpose_too_long" => PURPOSE_TOO_LONG,
            "agent_not_found" => "This Fonso can't be found.",
            _ => "The change wasn't taken, so nothing changed.",
        },
        Failure::CannotAsk => "The change wasn't taken, so nothing changed.",
        Failure::Unanswered => super::details_dialog::UNANSWERED,
        Failure::Unsent => super::details_dialog::NOT_SENT,
    }
}
